//! ⭐ ROW DU / NODE 5, PR 2 — THE POINTER CROSSES THE BOUNDARY.
//!
//! Row DU's premise needed one correction, filed as a fork and ruled on:
//! `jas_dispatch_event` takes a **document op**, not a pointer. Something has
//! to turn a pointer into an op, and in this codebase that something is
//! `CanvasTool::on_press` / `on_move` / `on_release`, driven by the workspace
//! YAML tool spec. **The shell must not do it** — hit-testing, marquee state
//! and tool modes are app logic, and putting them in C# is the BL1 violation
//! the boundary exists to prevent.
//!
//! So the pointer gets its own entry point, and the op channel keeps its job:
//! it carries what the TOOL emits, not what the mouse did.
//!
//! ⛔ **BL5: SCALARS ONLY.** No `string` parameter crosses here — not for the
//! tool id, not for the modifiers. A tool is selected by INDEX against a list
//! the shell reads back by index ([`jas_tool_count`] / [`jas_tool_name`]),
//! exactly as the corpus accessors already do, and the modifiers are bit flags.

use crate::document::model::Model;
use crate::ffi::{JasEngine, JasStatus};
use crate::tools::tool::CanvasTool;
use crate::interpreter::align_host;
use crate::panel_behavior::ALIGN_PANEL;

/// Which pointer transition crossed. Values are ABI: the shell sends these
/// integers, so they are appended to, never renumbered.
pub const KIND_PRESS: u32 = 0;
pub const KIND_MOVE: u32 = 1;
pub const KIND_RELEASE: u32 = 2;
/// A double-click, sent AFTER the second press/release pair (a browser's
/// `dblclick` order; docs/TESTING.md section 6). It reaches the active tool's
/// `on_double_click` and nothing else (jas STATUS-flask 750, 756: G11).
pub const KIND_DOUBLE_CLICK: u32 = 3;

/// Modifier bit flags. ABI, like the kinds above.
pub const MOD_SHIFT: u32 = 1 << 0;
pub const MOD_ALT: u32 = 1 << 1;
/// Whether a button is down during a move. Canvas has no such concept; the
/// tool trait does (`on_move`'s `dragging`), and the shell is the only thing
/// that knows.
pub const MOD_DRAGGING: u32 = 1 << 2;
/// The platform's command modifier (Ctrl on Windows). W5-3a carries it so a
/// menu chord is never mistaken for a bare tool letter; no chord acts yet.
pub const MOD_CMD: u32 = 1 << 3;
/// The key is held down and says itself again. For [`key_event_str`] alone.
pub(crate) const MOD_REPEAT: u32 = 1 << 4;

/// Named keys for [`jas_key_event`] (crate-private since #465), as their ASCII control codes. Any other
/// `code` is a Unicode scalar: the CHARACTER the key produced, never a
/// virtual-key number, so the shell need not know the core's key table.
pub(crate) const KEY_BACKSPACE: u32 = 0x08;
pub(crate) const KEY_ENTER: u32 = 0x0D;
pub(crate) const KEY_ESCAPE: u32 = 0x1B;
pub(crate) const KEY_DELETE: u32 = 0x7F;
// The caret keys, as the AppKit function-key code points (NSUpArrowFunctionKey
// and its neighbours, Unicode private use), so no printable character collides.
pub(crate) const KEY_ARROW_UP: u32 = 0xF700;
pub(crate) const KEY_ARROW_DOWN: u32 = 0xF701;
pub(crate) const KEY_ARROW_LEFT: u32 = 0xF702;
pub(crate) const KEY_ARROW_RIGHT: u32 = 0xF703;
pub(crate) const KEY_HOME: u32 = 0xF729;
pub(crate) const KEY_END: u32 = 0xF72B;
pub(crate) const KEY_TAB: u32 = 0x09;

/// `select_tool` targets in `workspace/shortcuts.yaml` the shell CANNOT select,
/// by declaration. A key bound to one is not handled. Empty since 2026-10-20:
/// `type`, the native Type tool, is in `TOOL_IDS` and takes the keys typed
/// (the 10-20 feel sitting, finding 3), so its `T` selects it.
pub(crate) const KEY_NOT_SELECTABLE: &[&str] = &[];

/// Tools in `TOOL_IDS` that are NATIVE, not workspace YAML tools, so the
/// workspace's tool table does not list them: built by name in `build_tool`.
#[cfg(test)]
const NATIVE_TOOL_IDS: &[&str] = &["type", "type_on_path"];

/// The tools the shell may select, by index. Order is ABI.
///
/// ⛔ NOT `Workspace::load()`'s map order. A `serde_json::Map` iterates in
/// whatever order it was built, so an index into it would silently repoint at
/// a different tool the next time the workspace bundle is recompiled — the
/// shell would send "3" and get a different tool than the one the user picked.
/// This list is explicit and this crate owns it.
pub const TOOL_IDS: &[&str] = &[
    "selection",
    "interior_selection",
    "partial_selection",
    "rect",
    "ellipse",
    "line",
    "pen",
    "pencil",
    "zoom",
    // W5-1 (2026-10-09): every other workspace tool, APPENDED in alphabetical
    // order so the nine indexes above keep their meaning. Each builds in the
    // web-free engine (the wave-3 census, 27/27). Since W5-2 every one is
    // selectable from the shell by `SB_TOOL=<index>`: idle motion is forwarded
    // and proved safe for all of them (`an_unpressed_move_changes_no_tools_document`).
    // Keys and double-click are not forwarded yet (W5-3).
    "add_anchor_point",
    "anchor_point",
    "artboard",
    "blob_brush",
    "delete_anchor_point",
    "eyedropper",
    "hand",
    "lasso",
    "magic_wand",
    "paintbrush",
    "path_eraser",
    "polygon",
    "rotate",
    "rounded_rect",
    "scale",
    "shear",
    "smooth",
    "star",
    // 2026-10-20 (the 10-20 feel sitting, finding 3): the Type tool, APPENDED
    // so every index above keeps its meaning. It is native, not a workspace
    // YAML tool, so `build_tool` builds it by name.
    "type",
    // 2026-11-12 (STATUS-flask 865: the popover pick was refused on Windows):
    // Type on a Path, native like Type, APPENDED.
    "type_on_path",
    // 2026-12-22 (GRADIENT_TOOL.md): APPENDED.
    "gradient",
];

/// How many tools the shell may select. Pairs with [`jas_tool_name`].
///
/// # Safety
/// Takes no pointers; `unsafe` only for ABI uniformity with the rest of the
/// surface, so a C consumer sees one calling convention.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_tool_count() -> usize {
    TOOL_IDS.len()
}

/// The tool id at `index`, as static UTF-8 bytes plus a length.
///
/// ⛔ NO ALLOCATION AND NO `jas_free`. The ids are `&'static str` in this
/// binary, so the pointer is valid for the process and the shell copies what it
/// needs -- the same shape `jas_corpus_name` uses, and the reason BL4 has
/// nothing to say about it. Returns NULL and writes 0 for an index out of
/// range: a wild pointer is what the fail-closed doctrine is FOR.
///
/// # Safety
/// `out_len` must be NULL or valid for one `usize` write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_tool_name(index: usize, out_len: *mut usize) -> *const u8 {
    let Some(id) = TOOL_IDS.get(index) else {
        if !out_len.is_null() { unsafe { *out_len = 0 }; }
        return std::ptr::null();
    };
    if !out_len.is_null() { unsafe { *out_len = id.len() }; }
    id.as_ptr()
}

/// Row 528: the active tool's canonical cursor token, as static UTF-8 bytes
/// plus a length.
///
/// ⛔ NO ALLOCATION AND NO `jas_free`. The token is `&'static str` from
/// `canonical_cursor_token` (same ownership rule as [`jas_tool_name`]), so the
/// shell copies what it needs and frees nothing. Returns NULL and writes 0 when
/// `e` is NULL (fail-closed).
///
/// # Safety
/// `e` must be NULL or a pointer from `jas_engine_new` that is still live.
/// `out_len` must be NULL or valid for one `usize` write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_canvas_cursor(e: *mut JasEngine, out_len: *mut usize) -> *const u8 {
    let Some(engine) = (unsafe { e.as_ref() }) else {
        if !out_len.is_null() { unsafe { *out_len = 0 }; }
        return std::ptr::null();
    };
    let slot = engine.tool_slot();
    let token = match slot.as_ref() {
        Some((idx, tool)) => {
            let id = TOOL_IDS.get(*idx).copied().unwrap_or(TOOL_IDS[0]);
            let ov = tool.cursor_css_override();
            crate::tools::yaml_tool::canonical_cursor_token(id, ov.as_deref())
        }
        None => crate::tools::yaml_tool::canonical_cursor_token(TOOL_IDS[0], None),
    };
    if !out_len.is_null() { unsafe { *out_len = token.len() }; }
    token.as_ptr()
}

/// The [`TOOL_IDS`] index a `select_tool` routing id names: the id itself, or
/// the anchor tools' short routing form (`add_anchor` → `add_anchor_point`,
/// `ToolKind::panel_state_name`). None when no selectable tool has that id.
pub(crate) fn selectable_index(id: &str) -> Option<usize> {
    TOOL_IDS.iter().position(|t| *t == id)
        .or_else(|| TOOL_IDS.iter().position(|t| *t == format!("{id}_point")))
}

/// The two workspace state names that are not the tool's YAML id -- the
/// inverse [`selectable_index`] needs when the core WRITES `active_tool`. An
/// explicit table, not a `_point` strip: `anchor_point` is itself a tool id.
const STATE_NAME_TO_ID: &[(&str, &str)] = &[
    ("add_anchor", "add_anchor_point"),
    ("delete_anchor", "delete_anchor_point"),
];

/// The workspace state name for a [`TOOL_IDS`] id: the inverse of the above.
fn state_name_for_id(id: &str) -> &str {
    STATE_NAME_TO_ID.iter().find(|(_, i)| *i == id).map_or(id, |(n, _)| *n)
}

/// What [`sync_tool_to_state`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolSync {
    /// The pointer already drives the tool `active_tool` names (or none is set).
    Same,
    /// The pointer now drives it: leave, then enter.
    Switched,
    /// `active_tool` named a tool no shell tool answers, so it was written
    /// BACK to the tool the pointer drives -- the toolbar's checked button must
    /// never claim a tool that is not the one in use.
    Refused,
}

/// Make the pointer's tool agree with the workspace's `active_tool`, after
/// anything that may have written it (a toolbar click runs `select_tool`).
/// The switch is the one [`jas_set_tool`] makes: leave, then enter.
pub(crate) fn sync_tool_to_state(engine: &JasEngine) -> ToolSync {
    let Some(name) = engine.active_tool_state() else { return ToolSync::Same };
    let current = engine.tool_slot().as_ref().map(|(i, _)| *i);
    match selectable_index(&name) {
        Some(want) if current == Some(want) => ToolSync::Same,
        Some(want) if switch_tool(engine, want) == JasStatus::Ok => ToolSync::Switched,
        _ => {
            if let Some(i) = current {
                engine.set_active_tool_state(state_name_for_id(TOOL_IDS[i]));
            }
            ToolSync::Refused
        }
    }
}

/// Select the tool the pointer drives, by index into [`TOOL_IDS`].
///
/// # Safety
/// `e` must be NULL or a pointer from `jas_engine_new` that is still live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_set_tool(e: *mut JasEngine, index: usize) -> JasStatus {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasStatus::NullHandle };
    switch_tool(engine, index)
}

/// The tool switch behind [`jas_set_tool`] and [`sync_tool_to_state`]. It also
/// writes `active_tool`, so the toolbar's checked button is the tool the pointer
/// drives however the tool was picked: one truth, read by both.
fn switch_tool(engine: &JasEngine, index: usize) -> JasStatus {
    // Taking the tool that is already in use does nothing (TOOLS.md).
    if engine.tool_slot().as_ref().is_some_and(|(i, _)| *i == index) { return JasStatus::Ok; }
    let Some(next) = take(engine, index) else { return JasStatus::MissingTarget };
    let was = change_tool(engine, (index, next), true);
    lay_down(engine, was);
    JasStatus::Ok
}

/// The tools a document has used, less those in hand or lent: what one has
/// written into its private state (the Eyedropper's sample, the reference point)
/// is there when it is taken again, for as long as the document is open.
pub(crate) type ToolsLeft = std::collections::HashMap<usize, Box<dyn CanvasTool>>;

/// The tool of a [`TOOL_IDS`] index, not yet taken up: the one this document has
/// used before, or a new one.
pub(crate) fn take(engine: &JasEngine, index: usize) -> Option<Box<dyn CanvasTool>> {
    let left = engine.tools_left.borrow_mut().remove(&index);
    left.or_else(|| build_tool(TOOL_IDS.get(index)?))
}

/// A tool that is not in hand any more.
pub(crate) fn lay_down(engine: &JasEngine, was: Option<(usize, Box<dyn CanvasTool>)>) {
    engine.tools_left.borrow_mut().extend(was);
}

/// The engine holds a tool from here on: the first, if it held none.
pub(crate) fn hold_a_tool(engine: &JasEngine) -> JasStatus {
    if engine.tool_slot().is_some() { JasStatus::Ok } else { switch_tool(engine, 0) }
}

/// Put `next` in the pointer's hand, and hand back the tool that was there.
/// `enter`: it is taken anew; a tool that a held key lent, or that comes back
/// after that, is not (TOOLS.md, "Keys").
pub(crate) fn change_tool(engine: &JasEngine, next: (usize, Box<dyn CanvasTool>), enter: bool)
    -> Option<(usize, Box<dyn CanvasTool>)> {
    let (index, mut built) = next;
    // ⛔ A SWITCH IS LEAVE-THEN-ENTER, NEVER A SLOT ASSIGNMENT (W5-0). The old
    // tool's `on_leave` is what commits work in flight (the pen's open path),
    // and the new tool's `on_enter` resets state it shares with others (the
    // pen's thread-local anchor buffer). Both apps switch this way (Swift's
    // `CanvasSubwindow` tool observer, the web app's `active_tool` route in
    // `renderer.rs`); an assignment alone drops the path and keeps the anchors.
    let mut slot = engine.tool_slot();
    // What the old tool says at its end (the pen: its layer takes no drawing).
    let said = slot.as_mut().and_then(|(_, old)| {
        engine.with_model_mut(|m| old.deactivate(m));
        old.take_opened_dialog()
    });
    if enter { engine.with_model_mut(|m| built.activate(m)); }
    let was = slot.replace((index, built));
    drop(slot);
    engine.set_active_tool_state(state_name_for_id(TOOL_IDS[index]));
    if let Some((id, params)) = said {
        crate::ffi::open_tool_dialog(engine, &id, &params);
    }
    was
}

/// Tell the core the display's physical-pixels-per-DIP.
///
/// ⛔ REFUSED, NOT CLAMPED, on a scale that cannot describe a display. A zero
/// or negative scale would divide every pointer into infinity or mirror it, and
/// a NaN would poison every comparison downstream silently -- the kind of bad
/// input that is far better named at the boundary than debugged at the tool.
///
/// # Safety
/// `e` must be NULL or a pointer from `jas_engine_new` that is still live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_set_dpi_scale(e: *mut JasEngine, scale: f64) -> JasStatus {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasStatus::NullHandle };
    if !(scale.is_finite() && scale > 0.0) { return JasStatus::BadParamType; }
    engine.set_dpi_scale(scale);
    JasStatus::Ok
}

/// Tell the core the size of the surface it draws into, in PHYSICAL pixels,
/// the units the shell's swapchain and every pointer are in. The core keeps
/// the model's viewport in DIPs from it (and re-derives it on a scale change),
/// which is what Fit in Window, Fit Artboard and the View menu's zoom anchor
/// centre on. Before this the viewport stayed at the model's 888x900 default
/// whatever the window was.
///
/// ⛔ REFUSED, NOT CLAMPED, like [`jas_set_dpi_scale`]: a zero, negative or
/// non-finite size cannot describe a surface, and it changes nothing.
///
/// # Safety
/// `e` must be NULL or a pointer from `jas_engine_new` that is still live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_set_viewport_size(e: *mut JasEngine, w: f64, h: f64) -> JasStatus {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasStatus::NullHandle };
    if !(w.is_finite() && w > 0.0 && h.is_finite() && h > 0.0) { return JasStatus::BadParamType; }
    engine.set_surface_px(w, h);
    JasStatus::Ok
}

/// ⭐ THE POINTER ITSELF. `x` and `y` are PHYSICAL pixels -- what the shell's
/// swapchain is sized in -- and this function converts them to DIPs before the
/// tool sees them. `mods` is a bitmask of `MOD_*`.
///
/// The tool it drives emits document ops through the channel that already
/// exists; nothing about a marquee, a hit test or a tool mode crosses the
/// boundary. That is the whole point (BL1).
///
/// # Safety
/// `e` must be NULL or a pointer from `jas_engine_new` that is still live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_pointer_event(
    e: *mut JasEngine,
    kind: u32,
    x: f64,
    y: f64,
    mods: u32,
) -> JasStatus {
    // Row 466: harvest the Align key first, so the key intercept never reads a
    // key that writes since the last crossing dropped.
    if let Some(engine) = unsafe { e.as_ref() } { engine.harvest_align_key(); }
    // Row 78 step 3: the pointer, then the Layers reveal if it moved the selection.
    let out = unsafe { jas_pointer_event_inner(e, kind, x, y, mods) };
    if let Some(engine) = unsafe { e.as_ref() } { engine.reveal_layers_selection_if_changed(); engine.harvest_align_key(); }
    out
}

/// [`jas_pointer_event`]'s body; the extern wraps it with the Layers reveal.
unsafe fn jas_pointer_event_inner(
    e: *mut JasEngine,
    kind: u32,
    x: f64,
    y: f64,
    mods: u32,
) -> JasStatus {
    // Recorded BEFORE the null check: a refused call still crossed, and at
    // mousemove rates the refused ones are exactly the ones worth counting.
    crate::ffi_instr::record(crate::ffi_instr::Crossing::PointerEvent, 0, 0);
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasStatus::NullHandle };
    if !matches!(kind, KIND_PRESS | KIND_MOVE | KIND_RELEASE | KIND_DOUBLE_CLICK) {
        return JasStatus::UnknownVerb;
    }

    // PHYSICAL -> DIP, here, on this side of the boundary.
    let s = engine.dpi_scale();
    let (dx, dy) = (x / s, y / s);

    let shift = mods & MOD_SHIFT != 0;
    let alt = mods & MOD_ALT != 0;
    let dragging = mods & MOD_DRAGGING != 0;

    // The Gradient panel's eyedropper (row 198, step 4): while its button's
    // key is set, the next press samples a colour for the selected stop and
    // the tool never sees it (`gradient_host::pick_stop_colour`). Before the
    // Align intercept, so a pick is never read as a key-object designation.
    if kind == KIND_PRESS {
        engine.lent_key_is_used();
        // A press is on the view as it will be.
        engine.with_model_mut(|m| m.finish_glide());
        let picked = engine.with_store_mut(|store| {
            engine.with_model_mut(|m| crate::interpreter::gradient_host::pick_stop_colour(m, store, dx, dy))
        });
        if picked {
            return JasStatus::Ok;
        }
        if crate::ffi_screen::press_picks_drawn_color(engine, dx, dy, shift, alt) {
            return JasStatus::Ok;
        }
    }

    // The Align panel's key-object intercept (ALIGN.md §Key-object
    // designation), in the web canvas's order (`workspace/app.rs`, mousedown):
    // while Align To is the key object, a plain press designates, re-designates
    // or clears the key and the tool never sees it. Shift and Alt presses are
    // selection modifiers and go to the tool. Until 2026-10-18 the engine had
    // no intercept, so key-object mode could never get a key and every Align
    // and Distribute button stayed disabled on Windows.
    if kind == KIND_PRESS && !shift && !alt {
        let consumed = engine.with_store_mut(|store| {
            if store.get_panel(ALIGN_PANEL, "align_to").as_str() != Some("key_object") {
                return false;
            }
            let current = align_host::path_value(store.get_panel(ALIGN_PANEL, "key_object_path"));
            let key = engine.with_model(|m| align_host::designate_key_object(m, current.as_ref(), dx, dy));
            store.set_panel(ALIGN_PANEL, "key_object_path", align_host::path_store_value(key.as_ref()));
            true
        });
        if consumed {
            return JasStatus::Ok;
        }
    }

    // The tool runs on its own store, so tell it the Artboards panel's facts
    // (selection, anchor), the paint and its options before every event.
    let mut news = engine.tool_news();
    // A new text is made at a press or a release, in what the Character panel shows.
    if matches!(kind, KIND_PRESS | KIND_RELEASE) {
        use crate::interpreter::character_host::{live_values, CharacterPanelState, NewTextLook, NEW_TEXT};
        let own = engine.with_store_mut(|s| CharacterPanelState::from_store(s));
        let shown = engine.with_model(|m| live_values(m.document()));
        news.1.insert(NEW_TEXT.into(), NewTextLook::fields(&own, &shown));
    }
    let mut slot = engine.tool_slot();
    if slot.is_none() {
        // Default to the first tool rather than refusing: a shell that never
        // called `jas_set_tool` still gets the selection tool, which is what
        // every drawing app opens with.
        let Some(mut built) = build_tool(TOOL_IDS[0]) else { return JasStatus::MissingTarget };
        // ⚠️ A SURVIVING MUTANT, RECORDED (W5-0): deleting this line reds no
        // arm, because selection's `on_enter` only writes `mode: 'idle'`, its
        // own declared default. It stays so the implicit tool is entered the
        // same way a picked one is; it gains a witness when TOOL_IDS[0] does.
        engine.with_model_mut(|m| built.activate(m));
        *slot = Some((0, built));
    }
    let (_, tool) = slot.as_mut().expect("just built");
    tell(tool.as_ref(), &news);

    engine.with_model_mut(|m| match kind {
        KIND_PRESS => tool.on_press(m, dx, dy, shift, alt),
        KIND_MOVE => tool.on_move(m, dx, dy, shift, alt, dragging),
        // The web's `dblclick` (workspace/app.rs, on_dblclick): the tool's
        // double-click handler and nothing else. The two clicks before it were
        // their own press/release pairs.
        KIND_DOUBLE_CLICK => tool.on_double_click(m, dx, dy),
        _ => tool.on_release(m, dx, dy, shift, alt),
    });
    // A dialog the tool opened (Scale's Alt-click) moves to the engine's store,
    // where `jas_dialog_plan` reads it (flask STATUS §285); the panel writes it
    // queued (the Artboard tool's click selection) go there too.
    let opened = tool.take_opened_dialog();
    let writes = tool.drain_pending_panel_writes();
    drop(slot);
    crate::ffi::apply_tool_panel_writes(engine, writes);
    if let Some((id, params)) = opened {
        crate::ffi::open_tool_dialog(engine, &id, &params);
    }
    JasStatus::Ok
}

/// One key press (W5-3a). ⛔ NOT EXPORTED since 2026-10-16 (#465): a shell sends
/// a key as `jas_dispatch_action({"key"})`, which calls this and replies; this
/// is the engine's key ORDER, kept in one place. `code` is a [`KEY_ESCAPE`]-style named key or the
/// Unicode scalar of the character the key produced; `mods` is `MOD_SHIFT |
/// MOD_ALT | MOD_CMD`. The order is the web keyboard path's
/// (`workspace/keyboard.rs`):
///   1. Escape, Enter, Delete and Backspace go to the ACTIVE TOOL's
///      `on_key_event` (Escape cancels a marquee, Enter commits the pen).
///   2. A character is resolved against `workspace/shortcuts.yaml` IN THE
///      CORE (`resolve_key`). Without `MOD_CMD`, a `select_tool` result
///      switches the tool as [`jas_set_tool`] does. With `MOD_CMD`, only
///      `undo` and `redo` act here (W5-3c); the clipboard chords are actions
///      `ffi::dispatch_key` runs, and other command chords stay the menu's.
/// Returns `Ok` when the key was handled and `UnknownVerb` when nothing
/// handled it, so the shell can let the key fall through to its own default.
///
/// # Safety
/// `e` must be NULL or a pointer from `jas_engine_new` that is still live.
pub(crate) unsafe fn jas_key_event(e: *mut JasEngine, code: u32, mods: u32) -> JasStatus {
    if e.is_null() { return JasStatus::NullHandle; }
    // The key's NAME, as `route_key` takes it: a named key or the character.
    let name: String = match code {
        KEY_ESCAPE => "Escape".into(),
        KEY_ENTER => "Enter".into(),
        KEY_DELETE => "Delete".into(),
        KEY_BACKSPACE => "Backspace".into(),
        KEY_ARROW_UP => "ArrowUp".into(),
        KEY_ARROW_DOWN => "ArrowDown".into(),
        KEY_ARROW_LEFT => "ArrowLeft".into(),
        KEY_ARROW_RIGHT => "ArrowRight".into(),
        KEY_HOME => "Home".into(),
        KEY_END => "End".into(),
        KEY_TAB => "Tab".into(),
        _ => match char::from_u32(code) {
            Some(ch) => ch.to_string(),
            None => return JasStatus::BadParamType,
        },
    };
    unsafe { key_event_str(e, &name, mods) }
}

/// String-key twin of [`jas_key_event`] so `ffi::dispatch_key` can deliver a
/// multi-scalar extended grapheme cluster (e.g. `e\u{0301}`) intact to the
/// active tool's `on_key_event`.
pub(crate) unsafe fn key_event_str(e: *mut JasEngine, name: &str, mods: u32) -> JasStatus {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasStatus::NullHandle };
    let km = crate::tools::tool::KeyMods {
        shift: mods & MOD_SHIFT != 0,
        ctrl: mods & MOD_CMD != 0,
        alt: mods & MOD_ALT != 0,
        meta: false,
    };
    // The eyedropper's armed pick takes an Escape first, and nothing else sees
    // it (`gradient_host::cancel_pick`; the web's and the Mac's order too).
    if name == "Escape" && engine.with_store_mut(crate::interpreter::gradient_host::cancel_pick) {
        return JasStatus::Ok;
    }
    use crate::workspace::resolve_key::{route_key, KeyRoute};
    // The ORDER is `route_key`'s, shared with the level-1 input-script runner.
    // flask STATUS §277: a YAML tool reports EVERY key handled once it declares
    // `on_keydown`, so its answer cannot mean "fall through": whether the tool
    // CAPTURES the keyboard or CLAIMS the key decides, as on the web.
    let route = {
        let slot = engine.tool_slot();
        route_key(name, km, |key| {
            slot.as_ref().is_some_and(|(_, t)| t.captures_keyboard() || t.claims_key(key))
        })
    };
    match route {
        // Delete and Backspace are the ACTION `delete_selection`:
        // `ffi::dispatch_key` runs it through `jas_dispatch_action` (its YAML,
        // which asks before stranding a live reference) before calling here,
        // so this arm is the not-reached answer too.
        KeyRoute::DeleteSelection => JasStatus::UnknownVerb,
        KeyRoute::ToolChar(ch) => {
            let news = engine.tool_news();
            let mut slot = engine.tool_slot();
            let Some((_, tool)) = slot.as_mut() else { return JasStatus::UnknownVerb };
            tell(tool.as_ref(), &news);
            let handled = engine.with_model_mut(|m| tool.on_key_event(m, &ch, km));
            if handled { JasStatus::Ok } else { JasStatus::UnknownVerb }
        }
        KeyRoute::ToolKey(key) => {
            // A claimed Delete reaches a tool that runs on its own store, so
            // hand it the Artboards panel's selection the engine's store holds
            // (the Artboard tool's Delete reads `artboards_panel_selection_ids`).
            if engine.tool_slot().as_ref().is_some_and(|(_, t)| t.claims_key(key)) {
                let news = engine.tool_news();
                if let Some((_, t)) = engine.tool_slot().as_ref() {
                    tell(t.as_ref(), &news);
                }
            }
            let mut slot = engine.tool_slot();
            // Row 186: Escape also exits mask isolation, then mask-editing
            // (`Model::exit_mask_mode_on_escape`, the web's order: the tool
            // takes the key, then the mask law runs). It runs with no tool too.
            let escape_exited = |handled: bool| {
                key == "Escape" && engine.with_model_mut(Model::exit_mask_mode_on_escape) || handled
            };
            let Some((_, tool)) = slot.as_mut() else {
                drop(slot);
                return if escape_exited(false) { JasStatus::Ok } else { JasStatus::UnknownVerb };
            };
            let handled = engine.with_model_mut(|m| tool.on_key_event(m, key, km));
            // A dialog the key opened in the tool (the Artboard tool's Delete
            // falling through to an orphaning `delete_selection`) moves to the
            // engine's store, as a pointer event's does.
            let opened = tool.take_opened_dialog();
            drop(slot);
            if let Some((id, params)) = opened {
                crate::ffi::open_tool_dialog(engine, &id, &params);
            }
            if escape_exited(handled) { JasStatus::Ok } else { JasStatus::UnknownVerb }
        }
        // Undo / Redo are ACTIONS (`doc.op`): `ffi::dispatch_key` runs them
        // through `jas_dispatch_action` before calling here (item 36).
        KeyRoute::Undo | KeyRoute::Redo => JasStatus::UnknownVerb,
        KeyRoute::SelectTool(id) => match selectable_index(&id) {
            Some(index) => engine.key_takes_tool(index, mods & MOD_REPEAT != 0),
            None => JasStatus::UnknownVerb,
        },
        // A clipboard chord is an ACTION that needs the shell's clipboard:
        // `ffi::dispatch_key` runs it through `jas_dispatch_action` before
        // calling here, so this arm is the not-reached answer.
        KeyRoute::Clipboard(_) => JasStatus::UnknownVerb,
        // A bound caret key (an arrow's `nudge_selection`) is an ACTION:
        // `ffi::dispatch_key` runs it through `jas_dispatch_action` before
        // calling here, so this arm is the not-reached answer too.
        KeyRoute::Action(_) => JasStatus::UnknownVerb,
        KeyRoute::Unhandled => JasStatus::UnknownVerb,
        KeyRoute::BadKey => JasStatus::BadParamType,
    }
}


/// How many elements the session currently has selected.
///
/// ⭐ IT EXISTS SO A RECEIPT CAN SAY A NUMBER. A photograph of a marquee proves
/// the overlay drew; it does not prove the pointer SELECTED anything, and those
/// are the two halves of node 5. With this the shell's own title bar carries the
/// count, so the picture and the claim are checked by the same run.
///
/// `usize::MAX` for a null engine -- a count cannot express a refusal, and
/// returning 0 there would read as "nothing selected", which is a lie about a
/// session that does not exist.
///
/// # Safety
/// `e` must be NULL or a pointer from `jas_engine_new` that is still live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_selection_len(e: *mut JasEngine) -> usize {
    let Some(engine) = (unsafe { e.as_ref() }) else { return usize::MAX };
    engine.with_document(|d| d.selection.len())
}

/// ⭐ ONE FRAME: the document, then the active tool's overlay on top of it.
///
/// ⛔ PAINTER-GENERIC ON PURPOSE, and that is what makes it testable. The D2D
/// export below (`ffi_paint::jas_paint_frame`) needs a GPU surface and cannot
/// run in a unit test; this function needs only a `Painter`, so a
/// `RecordingPainter` can read back exactly what a frame contains and assert
/// that the overlay is in it and lands AFTER the document.
///
/// The overlay is skipped, not faked, when no tool has been selected -- a
/// frame with no tool is a document, which is what `jas_paint_document` has
/// always drawn.
/// THE PASTEBOARD: the colour a native frame clears to, under everything,
/// in screen space -- the web canvas's layer 1 (`app_state.rs`), which fills
/// the viewport with the theme's `pane_bg` before the view transform, so a
/// white page shows against it. The colour of the `appearance` in use wins over
/// the base's (`None`: the theme's own). `None` when the workspace states none
/// (the caller keeps its clear).
pub(crate) fn pasteboard_color(appearance: Option<&str>) -> Option<crate::geometry::element::Color> {
    crate::interpreter::workspace::Workspace::load().and_then(|ws| pasteboard_color_of(ws.theme(), appearance))
}

/// [`pasteboard_color`] of a theme value (`workspace.json`'s `theme`).
pub(crate) fn pasteboard_color_of(theme: &serde_json::Value, appearance: Option<&str>) -> Option<crate::geometry::element::Color> {
    crate::interpreter::workspace::resolved_theme_colors(theme, appearance)
        .get("pane_bg")
        .and_then(serde_json::Value::as_str)
        .and_then(crate::geometry::element::Color::from_hex)
}
/// The drawing: the artboards and the elements, without the handles and the
/// tool's marks. `marks`: what the app shows with them too, which the Eyedropper
/// does not see ([`crate::ffi_screen`]): the lines and names about the artboards,
/// and all but an isolated container faded.
pub(crate) fn emit_drawing(engine: &JasEngine, p: &mut dyn crate::painter::Painter, marks: bool) {
    // The artboards, the web canvas's layers 2 and 4 to 8 (`render::render`): each
    // fill under the document, the lines and the names above it so no element
    // covers them (the sitting, finding 11). The pasteboard behind them is the
    // shell's, in screen space, as it is the web canvas's.
    engine.with_document(|doc| {
        for ab in &doc.artboards {
            let fill = match &ab.fill {
                // A Transparent artboard shows white (`artboard_fill_css`).
                crate::document::artboard::ArtboardFill::Transparent => Some(crate::geometry::element::Color::rgb(1.0, 1.0, 1.0)),
                crate::document::artboard::ArtboardFill::Color(hex) => crate::geometry::element::Color::from_hex(hex),
            };
            if let Some(c) = fill {
                p.fill_rect(artboard_rect(ab), &crate::painter::Brush::Solid(c), 1.0);
            }
        }
        // Row 185: the model's mask isolation, as the web canvas's layer 3.
        let isolation = engine.with_model(|m| m.mask_isolation_path.clone());
        // Row 202: the Model's persistent index, an O(1) clone, as the web's
        // `render()` installs it, instead of a rebuild per frame.
        let index = engine.with_model(|m| m.id_index().clone());
        // The brushes a path may name, as the web's `render()` installs them.
        let _brushes = crate::algorithms::brush_json::register_brush_libraries(
            engine.with_store_mut(|s| s.get_data_path("brush_libraries")));
        // A container isolated in the Layers panel is not the picker's affair either.
        let alone = engine.with_model(|m| m.isolation_stack.last().cloned());
        match (isolation, alone) {
            (None, Some(path)) if marks => crate::document::paint::emit_document_around(p, doc, index, &path),
            (isolation, _) => crate::document::paint::emit_document_with_index(p, doc, index, isolation.as_deref()),
        }
        if marks {
            let selected: Vec<String> = engine.with_store_mut(|s| s.get_panel("artboards_panel_content", "artboards_panel_selection").clone())
                .as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
            crate::painter::artboard_marks::draw_artboard_marks(p, doc, &selected);
        }
    });
}

pub(crate) fn emit_frame(engine: &JasEngine, p: &mut dyn crate::painter::Painter) {
    // THE VIEW, as the web canvas applies it (`app_state.rs`:
    // `translate(view_offset) . scale(zoom)` around `render::render`): the
    // document and the selection draw under it, and the tool's overlay after
    // the pop, because a tool's state is in viewport pixels already. Every tool
    // converts the pointer through this same view, so without it a pan moved
    // the hit mapping and not the picture (the 10-20 feel sitting, finding 1).
    // The identity view pushes nothing, so a frame at it is byte-identical to
    // what it was.
    let (z, ox, oy) = engine.with_model(|m| (m.zoom_level, m.view_offset_x, m.view_offset_y));
    let viewed = (z, ox, oy) != (1.0, 0.0, 0.0) && z > 0.0;
    if viewed {
        p.push_state(crate::painter::Transform { a: z, b: 0.0, c: 0.0, d: z, e: ox, f: oy });
    }
    emit_drawing(engine, p, true);
    // The SELECTION HIGHLIGHT, between the document and the tool's overlay --
    // the web canvas's order. Drawn whether or not a tool is set (a selection
    // made from the menu shows too), and it draws nothing when nothing is
    // selected, so an unselected frame is still exactly a document.
    engine.with_document(|doc| {
        let mut ctx = crate::painter::overlay_ctx::OverlayCtx::new(p);
        crate::painter::selection_overlay::draw_selection_overlays(&mut ctx, doc, z);
        ctx.finish();
    });
    if viewed {
        p.pop_state();
    }
    let news = engine.tool_news();
    let slot = engine.tool_slot();
    if let Some((_, tool)) = slot.as_ref() {
        tell(tool.as_ref(), &news);
        let mut ctx = crate::painter::overlay_ctx::OverlayCtx::new(p);
        engine.with_model(|m| tool.draw_overlay(m, &mut ctx));
        ctx.finish();
    }
}

pub(crate) fn tell(tool: &dyn crate::tools::tool::CanvasTool, (facts, state): &(serde_json::Value, serde_json::Map<String, serde_json::Value>)) {
    tool.set_document_facts(facts);
    tool.sync_global_state(state);
}

fn artboard_rect(ab: &crate::document::artboard::Artboard) -> crate::painter::Rect {
    crate::painter::Rect { x: ab.x, y: ab.y, w: ab.width, h: ab.height }
}

/// Build a `YamlTool` from the embedded workspace bundle -- the same path the
/// running app uses.
fn build_tool(id: &str) -> Option<Box<dyn CanvasTool>> {
    if id == "type" {
        return Some(Box::new(crate::tools::type_tool::TypeTool::new()));
    }
    if id == "type_on_path" {
        return Some(Box::new(crate::tools::type_on_path_tool::TypeOnPathTool::new()));
    }
    let ws = crate::interpreter::workspace::Workspace::load()?;
    let spec = ws.data().get("tools")?.get(id)?;
    Some(Box::new(crate::tools::yaml_tool::YamlTool::from_workspace_tool(spec)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// THE PASTEBOARD (flask's ⚠️(1) on #595: the white page was invisible on a
    /// white canvas). The web fills the viewport with the theme's `pane_bg`
    /// before the view (`app_state.rs`, layer 1); the native frame clears to it.
    /// The ACTIVE appearance's colours win over the base's, as a theme reads.
    #[test]
    fn the_pasteboard_is_the_active_appearances_pane_bg_over_the_base() {
        let base = serde_json::json!({"active": "dark", "base": {"colors": {"pane_bg": "#3c3c3c"}},
                                      "appearances": {"dark": {"label": "Dark"}}});
        assert_eq!(pasteboard_color_of(&base, None), crate::geometry::element::Color::from_hex("#3c3c3c"),
                   "an appearance with no colours reads the base");
        let light = serde_json::json!({"active": "light", "base": {"colors": {"pane_bg": "#3c3c3c"}},
                                       "appearances": {"light": {"colors": {"pane_bg": "#f0f0f0"}}}});
        assert_eq!(pasteboard_color_of(&light, None), crate::geometry::element::Color::from_hex("#f0f0f0"),
                   "the active appearance's own colour wins");
        assert_eq!(pasteboard_color_of(&serde_json::json!({}), None), None, "no theme, no colour: the caller keeps its clear");
        assert_eq!(pasteboard_color_of(&serde_json::json!({"base": {"colors": {"pane_bg": "nope"}}}), None), None,
                   "a colour that does not parse is none, never black");
        // The shipped workspace has one, and it is what the theme file states
        // for its active appearance, read here by the same two keys.
        let ws = crate::interpreter::workspace::Workspace::load().expect("the workspace");
        let t = ws.theme();
        let active = t["active"].as_str().expect("an active appearance");
        let want = t["appearances"][active]["colors"]["pane_bg"].as_str()
            .or_else(|| t["base"]["colors"]["pane_bg"].as_str()).expect("a pane_bg");
        assert_eq!(pasteboard_color(None), crate::geometry::element::Color::from_hex(want));
    }
    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{CommonProps, Element, LayerElem, PathCommand, RectElem};
    use crate::ffi::{jas_engine_free, jas_engine_new};

    /// Bugs 15 and 16: the stroke Weight and the Eyedropper's options are among
    /// what a tool is told.
    #[test]
    fn a_tool_is_told_the_weight_and_the_eyedropper_options() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        let engine = unsafe { &*e };
        engine.with_model_mut(|m| m.default_stroke = Some(crate::geometry::element::Stroke::new(
            crate::geometry::element::Color::BLACK, 8.0)));
        engine.with_store_mut(|s| s.set("eyedropper_fill", serde_json::json!(false)));
        let (_, told) = engine.tool_news();
        assert_eq!(told["stroke_width"].as_f64(), Some(8.0));
        assert_eq!(told["eyedropper_fill"], serde_json::json!(false));
        unsafe { jas_engine_free(e) };
    }

    /// A 100x80 rect at (20,30) in ONE layer, nothing selected.
    fn seed(e: *mut JasEngine) {
        let rect = Element::Rect(RectElem {
            x: 20.0, y: 30.0, width: 100.0, height: 80.0,
            rx: 0.0, ry: 0.0,
            // ⛔ A REAL FILL. A rect with `fill: None, stroke: None` hit-tests
            // exactly the same and paints NOTHING, so the frame arm below saw
            // an empty document and could not tell a working walk from a dead
            // one. It cost me one red to notice.
            fill: Some(crate::geometry::element::Fill::new(
                crate::geometry::element::Color::rgb(0.8, 0.16, 0.16))),
            stroke: None,
            fill_gradient: None, stroke_gradient: None,
            common: CommonProps { name: Some("R".to_string()), ..Default::default() },
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(rect)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        unsafe { &*e }.with_model_mut(|m| {
            *m = Model::new(
                Document { layers: vec![layer], selected_layer: 0,
                           selection: Vec::new(), ..Document::default() },
                None,
            );
        });
    }

    /// Two rects side by side: A at (20,30)+100x80, B at (220,30)+100x80.
    fn seed_two(e: *mut JasEngine) {
        let mk = |x: f64, name: &str| Element::Rect(RectElem {
            x, y: 30.0, width: 100.0, height: 80.0,
            rx: 0.0, ry: 0.0,
            fill: Some(crate::geometry::element::Fill::new(
                crate::geometry::element::Color::rgb(0.8, 0.16, 0.16))),
            stroke: None,
            fill_gradient: None, stroke_gradient: None,
            common: CommonProps { name: Some(name.to_string()), ..Default::default() },
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(mk(20.0, "A")), std::rc::Rc::new(mk(220.0, "B"))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        unsafe { &*e }.with_model_mut(|m| {
            *m = Model::new(
                Document { layers: vec![layer], selected_layer: 0,
                           selection: Vec::new(), ..Document::default() },
                None,
            );
        });
    }

    /// Dispatch one action JSON `{"action": action}` through the C ABI and free
    /// its reply span.
    fn act(e: *mut JasEngine, action: &str) {
        let req = serde_json::json!({ "action": action }).to_string();
        let out = unsafe { crate::ffi::jas_dispatch_action(e, req.as_ptr(), req.len()) };
        unsafe { crate::ffi::jas_free(out) };
    }

    /// Seed the Align panel's scope in key-object mode with rect B (`[0, 1]`)
    /// designated in both the panel scope and the global mirror.
    fn designate_b(e: *mut JasEngine) {
        let marker = serde_json::json!({ "__path__": [0, 1] });
        unsafe { &*e }.with_store_mut(|s| {
            if !s.has_panel(ALIGN_PANEL) {
                let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
                s.init_panel(ALIGN_PANEL, ws.panel_state_defaults(ALIGN_PANEL));
            }
            s.set_panel(ALIGN_PANEL, "align_to", serde_json::json!("key_object"));
            s.set_panel(ALIGN_PANEL, "key_object_path", marker.clone());
            s.set("align_key_object_path", marker);
        });
    }

    /// ALIGN.md §Panel state (row 466): an action crossing that deselects the
    /// Align key clears both its panel-scope and global copies.
    #[test]
    fn an_action_that_deselects_the_key_clears_both_copies() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed_two(e);
        designate_b(e);
        let copies = || unsafe { &*e }.with_store_mut(|s| (
            align_host::path_value(s.get_panel(ALIGN_PANEL, "key_object_path")),
            align_host::path_value(s.get("align_key_object_path")),
        ));
        act(e, "select_all");
        assert_eq!(selection_len(e), 2, "select_all selects A and B");
        assert_eq!(copies(), (Some(vec![0, 1]), Some(vec![0, 1])),
                   "keeping B selected keeps both copies of the key");
        act(e, "hide_selection");
        assert_eq!(selection_len(e), 0, "hide_selection clears the selection");
        assert_eq!(copies(), (None, None), "deselecting B clears both copies of the key");
        unsafe { jas_engine_free(e) };
    }

    /// ALIGN.md §Panel state (row 466): when document writes outside any
    /// crossing drop the key and later re-select its element, the Align
    /// operation harvests the watch first so nothing aligns to the dropped key.
    #[test]
    fn the_align_op_harvests_a_key_dropped_outside_any_crossing() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed_two(e);
        designate_b(e);
        act(e, "select_all");
        unsafe { &*e }.with_model_mut(|m| {
            let mut d = m.document().clone();
            d.selection = vec![ElementSelection::all(vec![0, 0])];
            m.edit_document(d);
            let mut d = m.document().clone();
            d.selection = vec![ElementSelection::all(vec![0, 0]), ElementSelection::all(vec![0, 1])];
            m.edit_document(d);
        });
        let rect_xs = || unsafe { &*e }.with_document(|d| {
            [vec![0, 0], vec![0, 1]]
                .into_iter()
                .map(|p| match d.get_element(&p) {
                    Some(Element::Rect(r)) => r.x,
                    other => panic!("expected rect at {p:?}, got {other:?}"),
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(rect_xs(), vec![20.0, 220.0]);
        act(e, "align_left");
        assert_eq!(rect_xs(), vec![20.0, 220.0],
                   "align_left harvests the dropped key before running and moves nothing");
        unsafe { jas_engine_free(e) };
    }

    /// Row 466: key-object mode on the Align panel's scope (seeded as a shell's
    /// first look leaves it), the selection tool, and A and B both selected.
    fn key_mode_with_both(e: *mut JasEngine) {
        unsafe { assert_eq!(jas_set_tool(e, 0), JasStatus::Ok) };
        unsafe { &*e }.with_store_mut(|s| {
            if !s.has_panel(ALIGN_PANEL) {
                let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
                s.init_panel(ALIGN_PANEL, ws.panel_state_defaults(ALIGN_PANEL));
            }
            s.set_panel(ALIGN_PANEL, "align_to", serde_json::json!("key_object"));
        });
        unsafe { &*e }.with_model_mut(|m| {
            let mut d = m.document().clone();
            d.selection = vec![ElementSelection::all(vec![0, 0]), ElementSelection::all(vec![0, 1])];
            m.set_document_for_test(d);
        });
    }

    /// A press and its release at (x, y) with `mods`.
    fn click(e: *mut JasEngine, x: f64, y: f64, mods: u32) {
        unsafe {
            jas_pointer_event(e, KIND_PRESS, x, y, mods);
            jas_pointer_event(e, KIND_RELEASE, x, y, mods);
        }
    }

    /// Row 466 (G58's review, finding 1): a key CLEARED by a press leaves no
    /// watch behind, so designating the same element again after it left the
    /// selection and came back holds, as on the Mac. With the watch left armed,
    /// the deselection marks it dropped and the crossing that designates B
    /// again finds it and clears the new key.
    #[test]
    fn a_key_cleared_by_a_press_and_designated_again_after_a_deselection_holds() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed_two(e);
        key_mode_with_both(e);
        let key = || unsafe { &*e }.with_store_mut(|s|
            align_host::path_value(s.get_panel(ALIGN_PANEL, "key_object_path")));
        click(e, 250.0, 60.0, 0);
        assert_eq!(key(), Some(vec![0, 1]), "a plain press on B designates B");
        click(e, 250.0, 60.0, 0);
        assert_eq!(key(), None, "a second plain press on the key clears it");
        click(e, 250.0, 60.0, MOD_SHIFT);
        assert_eq!(selection_len(e), 1, "a shift press toggles B out");
        click(e, 250.0, 60.0, MOD_SHIFT);
        assert_eq!(selection_len(e), 2, "a second shift press toggles B back");
        click(e, 250.0, 60.0, 0);
        assert_eq!(key(), Some(vec![0, 1]), "B is designated again and stays the key");
        unsafe { jas_engine_free(e) };
    }

    /// Row 466 (G58's review, finding 2): the pointer crossing harvests BEFORE
    /// the key intercept reads the key, so a key that writes outside any
    /// crossing dropped (B deselected, then selected again) is no key when the
    /// press lands, and a plain press on B designates it, as on the Mac. Read
    /// without that harvest, the dropped key is still current and the press
    /// clears it instead.
    #[test]
    fn a_press_on_a_key_dropped_outside_any_crossing_designates_it_again() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed_two(e);
        key_mode_with_both(e);
        let key = || unsafe { &*e }.with_store_mut(|s|
            align_host::path_value(s.get_panel(ALIGN_PANEL, "key_object_path")));
        click(e, 250.0, 60.0, 0);
        assert_eq!(key(), Some(vec![0, 1]), "a plain press on B designates B");
        unsafe { &*e }.with_model_mut(|m| {
            let mut d = m.document().clone();
            d.selection = vec![ElementSelection::all(vec![0, 0])];
            m.edit_document(d);
            let mut d = m.document().clone();
            d.selection = vec![ElementSelection::all(vec![0, 0]), ElementSelection::all(vec![0, 1])];
            m.edit_document(d);
        });
        assert_eq!(selection_len(e), 2);
        click(e, 250.0, 60.0, 0);
        assert_eq!(key(), Some(vec![0, 1]), "the press designates B, the dropped key being no key");
        unsafe { jas_engine_free(e) };
    }

    /// Row 466: a pointer crossing that deselects the key returns with the key
    /// cleared, before any later event: the shell reads the store between
    /// events (the panel's key), and the Mac clears it at the change itself.
    /// The next crossing's start would clear it too, so only a read right after
    /// the release sees the end-of-crossing harvest. A Shift+click takes its
    /// element out at the release (TOOLS.md, Selection).
    #[test]
    fn a_shift_click_that_deselects_the_key_returns_with_it_cleared() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed_two(e);
        key_mode_with_both(e);
        let key = || unsafe { &*e }.with_store_mut(|s|
            align_host::path_value(s.get_panel(ALIGN_PANEL, "key_object_path")));
        click(e, 250.0, 60.0, 0);
        assert_eq!(key(), Some(vec![0, 1]), "a plain press on B designates B");
        unsafe { jas_pointer_event(e, KIND_PRESS, 250.0, 60.0, MOD_SHIFT) };
        assert_eq!(selection_len(e), 2, "the shift press leaves B in");
        assert_eq!(key(), Some(vec![0, 1]), "and B is still the key");
        unsafe { jas_pointer_event(e, KIND_RELEASE, 250.0, 60.0, MOD_SHIFT) };
        assert_eq!(selection_len(e), 1, "the release takes B out");
        assert_eq!(key(), None, "the release that left B out returns with no key");
        unsafe { jas_engine_free(e) };
    }

    fn selection_len(e: *mut JasEngine) -> usize {
        unsafe { &*e }.with_document(|d| d.selection.len())
    }

    /// ⭐ THE POINTER THAT LANDS. A press outside the rect, a drag across it,
    /// a release — and the SELECTION TOOL, running inside the core, selects
    /// the element. Nothing in the shell knew where the rect was.
    #[test]
    fn a_press_drag_release_through_the_c_abi_selects_the_element() {
        // ⭐ ROW EK: the ONE crate-level counter lock. This test reaches an
        // export, and every export records a crossing on the process-global
        // counters -- so it races `ffi_instr`'s tests unless it takes this.
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed(e);
        assert_eq!(selection_len(e), 0, "nothing selected before the gesture");

        unsafe {
            assert_eq!(jas_set_tool(e, 0), JasStatus::Ok, "index 0 is 'selection'");
            assert_eq!(jas_pointer_event(e, KIND_PRESS, 10.0, 20.0, 0), JasStatus::Ok);
            assert_eq!(jas_pointer_event(e, KIND_MOVE, 140.0, 120.0, MOD_DRAGGING),
                       JasStatus::Ok);
            assert_eq!(jas_pointer_event(e, KIND_RELEASE, 140.0, 120.0, 0), JasStatus::Ok);
        }

        assert_eq!(selection_len(e), 1,
                   "the marquee enclosed the rect, so the tool selected it");
        unsafe { jas_engine_free(e) };
    }

    fn engine_on_fixture(fixture: &str) -> *mut JasEngine {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
        let svg = std::fs::read_to_string(format!("{root}/test_fixtures/svg/{fixture}")).unwrap();
        let e = jas_engine_new();
        unsafe { &*e }.replace_document(crate::geometry::svg::try_svg_to_document(&svg).unwrap());
        e
    }

    fn drag(e: *mut JasEngine, from: (f64, f64), to: (f64, f64)) {
        unsafe {
            jas_pointer_event(e, KIND_PRESS, from.0, from.1, 0);
            jas_pointer_event(e, KIND_MOVE, (from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0, MOD_DRAGGING);
            jas_pointer_event(e, KIND_MOVE, to.0, to.1, MOD_DRAGGING);
            jas_pointer_event(e, KIND_RELEASE, to.0, to.1, 0);
        }
    }

    /// A tool runs on its own store, so what the app knows (the paint, the
    /// tool's options) reaches it only when the engine hands it over, as the
    /// web and the Mac do before every event. It did not, and on Windows the
    /// Blob Brush painted with no fill and at its declared size.
    #[test]
    fn a_tool_paints_with_the_apps_paint_and_options() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let blob = |size: Option<f64>| {
            let e = engine_on_fixture("gradient_tool_setup.svg");
            let engine = unsafe { &*e };
            engine.with_model_mut(|m| m.default_fill = Some(crate::geometry::element::Fill::new(crate::geometry::element::Color::rgb(0.0, 1.0, 0.0))));
            if let Some(v) = size { engine.with_store_mut(|s| s.set("blob_brush_size", serde_json::json!(v))); }
            unsafe { jas_set_tool(e, selectable_index("blob_brush").unwrap()) };
            drag(e, (150.0, 100.0), (170.0, 100.0));
            let out = engine.with_document(|d| {
                let made = d.layers[0].children().unwrap().last().unwrap().clone();
                let Element::Path(path) = &*made else { panic!("a blob is a path: {made:?}") };
                let ys: Vec<f64> = path.d.iter().filter_map(|c| match c {
                    PathCommand::MoveTo { y, .. } | PathCommand::LineTo { y, .. } | PathCommand::CurveTo { y, .. } => Some(*y),
                    _ => None,
                }).collect();
                let high = ys.iter().copied().fold(f64::MIN, f64::max) - ys.iter().copied().fold(f64::MAX, f64::min);
                (made.fill().map(|f| f.color), high)
            });
            unsafe { jas_engine_free(e) };
            out
        };
        let (fill, declared) = blob(None);
        assert_eq!(fill, Some(crate::geometry::element::Color::rgb(0.0, 1.0, 0.0)), "the app's fill");
        let (_, height) = blob(Some(40.0));
        assert!((height - 40.0).abs() < 1.0, "a tip of 40 paints {height} high, and the declared one {declared}");
    }

    /// The Gradient tool edits the paint that is on top (GRADIENT_TOOL.md,
    /// *What the tool edits*), and its handles are that paint's from the first
    /// frame on: no event has reached the tool when it is drawn.
    #[test]
    fn the_gradient_tool_shows_and_edits_the_paint_on_top() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::painter::recording::RecordingPainter;
        let e = engine_on_fixture("gradient_tool_setup.svg");
        let engine = unsafe { &*e };
        engine.with_model_mut(|m| crate::document::controller::Controller::select_element(m, &vec![0, 4]));
        let frame = || { let mut p = RecordingPainter::new(); emit_frame(engine, &mut p); p.commands().len() };
        let bare = frame();
        unsafe { jas_set_tool(e, selectable_index("gradient").unwrap()) };
        assert_eq!(frame(), bare, "the fill is on top and is none: no handles");
        act(e, "toggle_fill_on_top");
        assert!(frame() > bare, "the stroke is on top: its handles, with no event yet");
        drag(e, (255.0, 130.0), (255.0, 160.0));
        engine.with_document(|d| {
            let it = d.get_element(&vec![0, 4]).unwrap();
            assert_eq!(it.stroke_gradient().map(|g| g.angle), Some(-90.0), "the stroke's");
            assert!(it.fill_gradient().is_none(), "and not the fill's");
        });
        unsafe { jas_engine_free(e) };
    }

    fn selected_paths(e: *mut JasEngine) -> Vec<Vec<usize>> {
        unsafe { &*e }.with_document(|d| d.selection.iter().map(|s| s.path.to_vec()).collect())
    }

    /// The midpoint of the line inside complex_document.svg's group `[0, 2]`,
    /// read from the document, never typed (jas STATUS-flask 756).
    fn grouped_line_midpoint(e: *mut JasEngine) -> (f64, f64) {
        unsafe { &*e }.with_document(|d| match d.get_element(&vec![0, 2, 0].into()) {
            Some(Element::Line(l)) => ((l.x1 + l.x2) / 2.0, (l.y1 + l.y2) / 2.0),
            other => panic!("the fixture's [0, 2, 0] is not a line: {other:?}"),
        })
    }

    /// G11 THROUGH THE C ABI (jas STATUS-flask 750, 756): press, release, press,
    /// release, then KIND_DOUBLE_CLICK on a group enters it, so the next click
    /// on the same point selects the group's CHILD. The grammar's order, a
    /// browser's `dblclick` order. Mirrors jas's Swift arm.
    #[test]
    fn a_double_click_on_a_group_enters_it_so_a_click_selects_its_child() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = engine_on_fixture("complex_document.svg");
        let (x, y) = grouped_line_midpoint(e);
        unsafe {
            assert_eq!(jas_set_tool(e, 0), JasStatus::Ok, "index 0 is 'selection'");
            for _ in 0..2 {
                assert_eq!(jas_pointer_event(e, KIND_PRESS, x, y, 0), JasStatus::Ok);
                assert_eq!(jas_pointer_event(e, KIND_RELEASE, x, y, 0), JasStatus::Ok);
            }
            assert_eq!(jas_pointer_event(e, KIND_DOUBLE_CLICK, x, y, 0), JasStatus::Ok,
                       "the double-click kind is accepted");
            assert_eq!(jas_pointer_event(e, KIND_PRESS, x, y, 0), JasStatus::Ok);
            assert_eq!(jas_pointer_event(e, KIND_RELEASE, x, y, 0), JasStatus::Ok);
        }
        assert_eq!(selected_paths(e), vec![vec![0, 2, 0]],
                   "inside the isolated group, a click selects the child");
        unsafe { jas_engine_free(e) };
    }

    /// ROW 198, STEP 4: THE GRADIENT EYEDROPPER'S PRESS. With the button's key
    /// set, a press on the blue rect writes blue to the selected stop of the
    /// SELECTED (red) rect, clears the key, and the tool never sees it: the
    /// red rect stays selected. The control is a press on empty canvas with
    /// the key set: nothing is written, the key is cleared, the selection stays.
    #[test]
    fn the_gradient_eyedropper_press_picks_the_stop_colour_and_the_tool_never_sees_it() {
        use crate::interpreter::gradient_host::{GRADIENT_PANEL, PICKING_KEY};
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = engine_on_fixture("three_rects.svg");
        // The panel is opened with stop 0 selected, as the dock opens it (a
        // `set_panel` on a panel the store never opened writes nothing).
        let arm = |e: *mut JasEngine| unsafe { &*e }.with_store_mut(|s| {
            s.init_panel(GRADIENT_PANEL, [("selected_stop_index".to_string(), serde_json::json!(0))].into_iter().collect());
            s.set(PICKING_KEY, serde_json::json!(true));
        });
        let fill_stops = |e: *mut JasEngine| unsafe { &*e }.with_document(|d| {
            d.get_element(&vec![0, 0].into()).and_then(|r| r.fill_gradient().cloned())
                .map(|g| g.stops.iter().map(|s| s.color.to_hex()).collect::<Vec<_>>())
        });
        unsafe {
            assert_eq!(jas_set_tool(e, 0), JasStatus::Ok);
            assert_eq!(jas_pointer_event(e, KIND_PRESS, 20.0, 20.0, 0), JasStatus::Ok);
            assert_eq!(jas_pointer_event(e, KIND_RELEASE, 20.0, 20.0, 0), JasStatus::Ok);
        }
        assert_eq!(selected_paths(e), vec![vec![0, 0]], "the red rect is selected");
        // Control first: a pick on nothing writes nothing and ends the pick.
        arm(e);
        unsafe { assert_eq!(jas_pointer_event(e, KIND_PRESS, 155.0, 5.0, 0), JasStatus::Ok) };
        assert_eq!(fill_stops(e), None, "a pick on nothing writes no gradient");
        assert_eq!(unsafe { &*e }.with_store_mut(|s| s.get(PICKING_KEY).clone()), serde_json::json!(false));
        assert_eq!(selected_paths(e), vec![vec![0, 0]], "and the tool did not deselect");
        // The pick on the blue rect, at its centre as the document holds it
        // (the import scales px to pt, so the SVG's numbers are not the point).
        let (bx, by) = unsafe { &*e }.with_document(|d| match d.get_element(&vec![0, 2].into()) {
            Some(Element::Rect(r)) => (r.x + r.width / 2.0, r.y + r.height / 2.0),
            other => panic!("the fixture's [0, 2] is not a rect: {other:?}"),
        });
        arm(e);
        unsafe { assert_eq!(jas_pointer_event(e, KIND_PRESS, bx, by, 0), JasStatus::Ok) };
        assert_eq!(fill_stops(e), Some(vec!["0000ff".to_string(), "ffffff".to_string()]),
                   "stop 0 of the red rect's seed takes the blue");
        assert_eq!(selected_paths(e), vec![vec![0, 0]], "the tool never saw the press");
        assert_eq!(unsafe { &*e }.with_store_mut(|s| s.get(PICKING_KEY).clone()), serde_json::json!(false));
        unsafe { jas_engine_free(e) };
    }

    /// The CONTROL: the same clicks with no double-click select the GROUP, so
    /// the arm above is decided by the double-click and nothing else.
    #[test]
    fn the_same_clicks_without_the_double_click_select_the_group() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = engine_on_fixture("complex_document.svg");
        let (x, y) = grouped_line_midpoint(e);
        unsafe {
            assert_eq!(jas_set_tool(e, 0), JasStatus::Ok);
            for _ in 0..3 {
                assert_eq!(jas_pointer_event(e, KIND_PRESS, x, y, 0), JasStatus::Ok);
                assert_eq!(jas_pointer_event(e, KIND_RELEASE, x, y, 0), JasStatus::Ok);
            }
        }
        assert_eq!(selected_paths(e), vec![vec![0, 2]], "not isolated: a click selects the group");
        unsafe { jas_engine_free(e) };
    }

    /// The kinds are ABI and APPENDED: 3 is the double-click, and the next
    /// integer is still refused by name, never read as a release.
    #[test]
    fn the_double_click_kind_is_three_and_four_is_still_unknown() {
        let _counters = crate::ffi_instr::test_lock::lock();
        assert_eq!((KIND_PRESS, KIND_MOVE, KIND_RELEASE, KIND_DOUBLE_CLICK), (0, 1, 2, 3));
        let e = engine_on_fixture("complex_document.svg");
        assert_eq!(unsafe { jas_pointer_event(e, 4, 1.0, 1.0, 0) }, JasStatus::UnknownVerb);
        unsafe { jas_engine_free(e) };
    }

    /// ALIGN.md §Key-object designation through the C ABI: in key-object mode
    /// a PLAIN press designates the selected element under it and the tool
    /// never sees it; a SHIFT press goes to the tool (here it toggles B out of
    /// the selection), and the key that left the selection is cleared.
    #[test]
    fn a_plain_press_designates_the_key_and_a_shift_press_that_deselects_it_clears_it() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed_two(e);
        let key = || unsafe { &*e }.with_store_mut(|s|
            align_host::path_value(s.get_panel(ALIGN_PANEL, "key_object_path")));
        unsafe {
            assert_eq!(jas_set_tool(e, 0), JasStatus::Ok);
            jas_pointer_event(e, KIND_PRESS, 10.0, 20.0, 0);
            jas_pointer_event(e, KIND_MOVE, 330.0, 120.0, MOD_DRAGGING);
            jas_pointer_event(e, KIND_RELEASE, 330.0, 120.0, 0);
        }
        assert_eq!(selection_len(e), 2, "the marquee selected A and B");
        // Selection mode first: a plain press is the tool's (no key written).
        unsafe {
            jas_pointer_event(e, KIND_PRESS, 250.0, 60.0, 0);
            jas_pointer_event(e, KIND_RELEASE, 250.0, 60.0, 0);
        }
        assert_eq!(key(), None, "outside key-object mode nothing is designated");
        // A shell's open seeds the panel's scope; a write to an unseeded
        // scope is dropped by the store.
        unsafe { &*e }.with_store_mut(|s| {
            s.init_panel(ALIGN_PANEL, Default::default());
            s.set_panel(ALIGN_PANEL, "align_to", serde_json::json!("key_object"));
        });
        // Re-select both (the press above may have narrowed the selection).
        unsafe { &*e }.with_model_mut(|m| {
            let mut d = m.document().clone();
            d.selection = vec![ElementSelection::all(vec![0, 0]), ElementSelection::all(vec![0, 1])];
            m.set_document_for_test(d);
        });
        unsafe {
            assert_eq!(jas_pointer_event(e, KIND_PRESS, 250.0, 60.0, 0), JasStatus::Ok);
        }
        assert_eq!(key(), Some(vec![0, 1]), "a plain press on B designates B");
        assert_eq!(selection_len(e), 2, "the designating press never reached the tool");
        unsafe {
            jas_pointer_event(e, KIND_RELEASE, 250.0, 60.0, 0);
        }
        assert_eq!(key(), Some(vec![0, 1]), "the release leaves a still-selected key alone");
        unsafe {
            jas_pointer_event(e, KIND_PRESS, 250.0, 60.0, MOD_SHIFT);
            jas_pointer_event(e, KIND_RELEASE, 250.0, 60.0, MOD_SHIFT);
        }
        assert_eq!(selection_len(e), 1, "the shift press reached the tool, which toggled B off");
        assert_eq!(key(), None, "B left the selection, so the key is cleared");
        unsafe { jas_engine_free(e) };
    }

    fn element_count(e: *mut JasEngine) -> usize {
        fn walk(el: &Element) -> usize {
            match el {
                Element::Layer(l) => l.children.iter().map(|c| walk(c)).sum(),
                Element::Group(g) => g.children.iter().map(|c| walk(c)).sum(),
                _ => 1,
            }
        }
        unsafe { &*e }.with_document(|d| d.layers.iter().map(|l| walk(l)).sum())
    }

    fn tool_index(id: &str) -> usize {
        TOOL_IDS.iter().position(|t| *t == id).expect("id is in TOOL_IDS")
    }

    /// ⛔ W5-0: SWITCHING TOOLS RUNS THE OLD TOOL'S `on_leave`. The pen's
    /// `on_leave` is what commits an in-progress path, so a switch that only
    /// reassigns the slot drops the path the person was drawing. Selection is
    /// the only tool the shell selects today, which is why this was invisible.
    #[test]
    fn switching_away_from_the_pen_commits_its_path() {
        let _counters = crate::ffi_instr::test_lock::lock();
        crate::interpreter::anchor_buffers::clear("pen");
        let e = jas_engine_new();
        seed(e);
        let before = element_count(e);
        unsafe {
            assert_eq!(jas_set_tool(e, tool_index("pen")), JasStatus::Ok);
            for x in [200.0, 260.0] {
                assert_eq!(jas_pointer_event(e, KIND_PRESS, x, 200.0, 0), JasStatus::Ok);
                assert_eq!(jas_pointer_event(e, KIND_RELEASE, x, 200.0, 0), JasStatus::Ok);
            }
            assert_eq!(element_count(e), before, "two clicks place anchors and add nothing yet");
            assert_eq!(jas_set_tool(e, tool_index("rect")), JasStatus::Ok);
        }
        assert_eq!(element_count(e), before + 1,
                   "leaving the pen commits its two-anchor path as one element");
        assert_eq!(crate::interpreter::anchor_buffers::length("pen"), 0,
                   "and its anchor buffer is cleared");
        unsafe { jas_engine_free(e) };
    }

    /// ⛔ W5-0: SELECTING A TOOL RUNS ITS `on_enter`. The pen's anchor buffer
    /// is thread-local, so anchors left by anything else are still there when
    /// the pen is picked; its `on_enter` is what clears them. A stale buffer
    /// would turn the person's first click into the third anchor of a path
    /// they never started.
    #[test]
    fn selecting_the_pen_runs_its_on_enter() {
        let _counters = crate::ffi_instr::test_lock::lock();
        crate::interpreter::anchor_buffers::clear("pen");
        for x in [1.0, 2.0, 3.0] { crate::interpreter::anchor_buffers::push("pen", x, x); }
        assert_eq!(crate::interpreter::anchor_buffers::length("pen"), 3, "the control: stale anchors are present");
        let e = jas_engine_new();
        unsafe { assert_eq!(jas_set_tool(e, tool_index("pen")), JasStatus::Ok) };
        assert_eq!(crate::interpreter::anchor_buffers::length("pen"), 0,
                   "the pen's on_enter cleared the stale buffer");
        unsafe { jas_engine_free(e) };
    }

    /// ⛔ W5-1: THE SHELL CAN SELECT EVERY TOOL THE ENGINE CAN BUILD, AND THE
    /// INDEXES IT ALREADY USES DO NOT MOVE. The tool list is ABI (an index is
    /// what crosses), so it grows by APPENDING: the first nine ids are pinned
    /// here by position, deliberately, because a reorder would silently repoint
    /// a shell that sends `6` for the pen. The SET is derived from the
    /// workspace bundle, never typed, so a tool added to `workspace/tools/`
    /// without a row here reds.
    #[test]
    fn the_tool_list_is_every_workspace_tool_and_appends_only() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("the workspace bundle");
        let mut want: Vec<String> = ws.data()["tools"].as_object().expect("tools").keys().cloned().collect();
        for id in NATIVE_TOOL_IDS {
            assert!(!want.iter().any(|w| w == id), "`{id}` is declared native but the workspace lists it");
            want.push(id.to_string());
        }
        want.sort();
        let mut got: Vec<String> = TOOL_IDS.iter().map(|s| s.to_string()).collect();
        got.sort();
        assert!(want.len() >= 20, "the workspace's tool set is not vacuous: {}", want.len());
        assert_eq!(got, want, "TOOL_IDS is exactly the workspace's tools and the declared native ones");
        assert_eq!(TOOL_IDS.len(), want.len(), "no id twice");
        assert_eq!(&TOOL_IDS[..9],
                   &["selection", "interior_selection", "partial_selection", "rect", "ellipse", "line", "pen", "pencil", "zoom"],
                   "the nine indexes a shell may already send keep their meaning");
        for (i, id) in TOOL_IDS.iter().enumerate() {
            assert!(build_tool(id).is_some(), "index {i} ({id}) builds in this engine");
        }
    }

    /// ⛔ THE REFUSAL LANE, BOTH SHAPES. A null engine and an unknown kind are
    /// REFUSED BY NAME, not absorbed — the fail-closed doctrine this seat has
    /// applied to every other crossing.
    #[test]
    fn a_pointer_the_boundary_cannot_honour_refuses_by_name() {
        // ⭐ ROW EK: the ONE crate-level counter lock. This test reaches an
        // export, and every export records a crossing on the process-global
        // counters -- so it races `ffi_instr`'s tests unless it takes this.
        let _counters = crate::ffi_instr::test_lock::lock();
        unsafe {
            assert_eq!(jas_pointer_event(std::ptr::null_mut(), KIND_PRESS, 0.0, 0.0, 0),
                       JasStatus::NullHandle, "a null engine must not fault");
        }
        let e = jas_engine_new();
        unsafe {
            assert_eq!(jas_pointer_event(e, 99, 0.0, 0.0, 0), JasStatus::UnknownVerb,
                       "an unknown pointer kind is refused, not treated as a press");
            assert_eq!(jas_set_tool(e, TOOL_IDS.len()), JasStatus::MissingTarget,
                       "an out-of-range tool index is refused, not clamped");

            // ⛔ AND A SCALE THAT CANNOT DESCRIBE A DISPLAY. Zero divides every
            // pointer into infinity, a negative mirrors it, and a NaN poisons
            // every comparison downstream in silence. Named at the boundary,
            // where the shell can still see which call it was.
            for bad in [0.0, -1.5, f64::NAN, f64::INFINITY] {
                assert_eq!(jas_set_dpi_scale(e, bad), JasStatus::BadParamType,
                           "scale {bad} must be refused");
            }
            assert_eq!(jas_set_dpi_scale(e, 1.25), JasStatus::Ok, "and a real one accepted");
            jas_engine_free(e);
        }
    }

    /// ⭐ THE DIP TRANSFORM IS INSIDE THE CORE, AT 100 % AND AT 150 %.
    ///
    /// The shell sends PHYSICAL pixels, because that is what its swapchain is
    /// sized in. At 150 % a physical (15,30) is DIP (10,20), and the gesture
    /// must reach the tool as the SAME document rectangle that physical
    /// (10,20) reaches at 100 %. If the shell were left to divide, every
    /// display-scale bug would be a C# bug -- exactly what BL1 forbids.
    ///
    /// The seeded rect spans DIP x 20..120, y 30..110, and this tool selects on
    /// INTERSECTION rather than enclosure (measured, not assumed: my first
    /// control asserted enclosure and the tool selected anyway).
    #[test]
    fn the_same_document_point_is_reached_at_100_and_150_percent() {
        // ⭐ ROW EK: the ONE crate-level counter lock. This test reaches an
        // export, and every export records a crossing on the process-global
        // counters -- so it races `ffi_instr`'s tests unless it takes this.
        let _counters = crate::ffi_instr::test_lock::lock();
        fn gesture(scale: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> usize {
            let e = jas_engine_new();
            seed(e);
            unsafe {
                assert_eq!(jas_set_dpi_scale(e, scale), JasStatus::Ok);
                jas_set_tool(e, 0);
                jas_pointer_event(e, KIND_PRESS, x0, y0, 0);
                jas_pointer_event(e, KIND_MOVE, x1, y1, MOD_DRAGGING);
                jas_pointer_event(e, KIND_RELEASE, x1, y1, 0);
            }
            let n = selection_len(e);
            unsafe { jas_engine_free(e) };
            n
        }

        // The same DIP rectangle (10,20)-(140,120), delivered at both scales.
        assert_eq!(gesture(1.0, 10.0, 20.0, 140.0, 120.0), 1, "100 %: selects");
        assert_eq!(gesture(1.5, 15.0, 30.0, 210.0, 180.0), 1,
                   "150 %: the same DIP rectangle in scaled physical px selects too");

        // ⛔ THE DISCRIMINATOR: ONE PAIR OF PHYSICAL NUMBERS, OPPOSITE OUTCOMES.
        // (150,150)-(210,210) is DIP (100,100)-(140,140) at 150 %, which clips
        // the rect's lower-right corner -- and DIP (150,150)-(210,210) at
        // 100 %, which is past its right edge entirely. Without this the two
        // arms above would pass on a build that ignored the scale completely.
        assert_eq!(gesture(1.5, 150.0, 150.0, 210.0, 210.0), 1,
                   "at 150 % this reaches the rect");
        assert_eq!(gesture(1.0, 150.0, 150.0, 210.0, 210.0), 0,
                   "the SAME physical numbers at 100 % miss it -- so the scale                     is genuinely read, not merely accepted");
    }

    /// ⭐ THE MODIFIER BITS REACH THE TOOL. `selection.yaml` branches on
    /// `event.modifiers.shift` to make a click ADDITIVE, so a shift-click on a
    /// second element keeps the first selected and a plain click replaces it.
    /// Both directions asserted: one alone would pass on a build that ignored
    /// the bitmask entirely.
    ///
    /// ⚠️ `MOD_DRAGGING` HAS NO ARM HERE, AND THAT IS MEASURED, NOT LAZY. No
    /// workspace tool reads `event.dragging` -- it is read only by `TypeTool`
    /// and `TypeOnPathTool`, hand-written tools that `TOOL_IDS` does not yet
    /// carry -- so a mutant that hard-codes `dragging: false` survives every
    /// arm in this file. The flag is forwarded because the trait takes it and
    /// those two tools will need it the moment they are selectable; it is not
    /// yet observable through this ABI, and pretending otherwise with a
    /// passing assertion would be worse than saying so.
    #[test]
    fn the_shift_bit_reaches_the_tool_and_changes_what_it_does() {
        // ⭐ ROW EK: the ONE crate-level counter lock. This test reaches an
        // export, and every export records a crossing on the process-global
        // counters -- so it races `ffi_instr`'s tests unless it takes this.
        let _counters = crate::ffi_instr::test_lock::lock();
        fn click_two(mods_on_second: u32) -> usize {
            let e = jas_engine_new();
            seed_two(e);
            unsafe {
                jas_set_tool(e, 0);
                // First element: a plain click at (40,50), inside rect A.
                jas_pointer_event(e, KIND_PRESS, 40.0, 50.0, 0);
                jas_pointer_event(e, KIND_RELEASE, 40.0, 50.0, 0);
                // Second element: a click at (240,50), inside rect B.
                jas_pointer_event(e, KIND_PRESS, 240.0, 50.0, mods_on_second);
                jas_pointer_event(e, KIND_RELEASE, 240.0, 50.0, mods_on_second);
            }
            let n = selection_len(e);
            unsafe { jas_engine_free(e) };
            n
        }
        assert_eq!(click_two(0), 1, "a plain second click REPLACES the selection");
        assert_eq!(click_two(MOD_SHIFT), 2,
                   "a shift second click ADDS to it -- so the bit crossed");
    }

    /// ⭐ AND THE ALT BIT, WHICH DOES SOMETHING ELSE ENTIRELY: `selection.yaml`
    /// makes an alt-drag DUPLICATE the dragged element, so the layer gains a
    /// child. Without this arm a build that read the alt bit off the SHIFT flag
    /// passed everything -- a mutant that did exactly that survived until this
    /// test existed.
    #[test]
    fn the_alt_bit_reaches_the_tool_as_a_different_verb() {
        // ⭐ ROW EK: the ONE crate-level counter lock. This test reaches an
        // export, and every export records a crossing on the process-global
        // counters -- so it races `ffi_instr`'s tests unless it takes this.
        let _counters = crate::ffi_instr::test_lock::lock();
        fn drag_from_inside(mods: u32) -> usize {
            let e = jas_engine_new();
            seed(e);
            unsafe {
                jas_set_tool(e, 0);
                jas_pointer_event(e, KIND_PRESS, 40.0, 50.0, 0);
                jas_pointer_event(e, KIND_MOVE, 70.0, 80.0, mods | MOD_DRAGGING);
                jas_pointer_event(e, KIND_RELEASE, 70.0, 80.0, mods);
            }
            let n = unsafe { &*e }.with_document(|d| match &d.layers[0] {
                Element::Layer(l) => l.children.len(),
                _ => 0,
            });
            unsafe { jas_engine_free(e) };
            n
        }
        assert_eq!(drag_from_inside(0), 1, "a plain drag MOVES the one element");
        assert_eq!(drag_from_inside(MOD_ALT), 2,
                   "an alt-drag DUPLICATES it -- so the alt bit crossed, and                     crossed as alt rather than as shift");
    }

    /// ⭐ A FRAME CARRIES THE OVERLAY, AND CARRIES IT ON TOP.
    ///
    /// This is what makes a live selection PHOTOGRAPHABLE: `jas_paint_document`
    /// draws the document alone, so a selected element looked exactly like an
    /// unselected one. Asserted through a `RecordingPainter` rather than a GPU
    /// surface, which is why the law is testable at all.
    /// Row 202: the frame resolves a by-id reference through the Model's
    /// persistent index (borrowed, not rebuilt per frame): a reference to a
    /// sibling paints its target. A frame handed any other index reds here.
    #[test]
    fn a_frame_resolves_a_reference_through_the_models_index() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::geometry::element::{Color, CommonProps, Element, Fill, RectElem};
        use crate::geometry::live::{ElementRef, LiveVariant, ReferenceElem};
        use crate::painter::recording::{Command, RecordingPainter};
        let white = || Some(Fill { color: Color::WHITE, opacity: 1.0 });
        let mut doc = crate::document::document::Document::default();
        let kids = doc.layers[0].children_mut().unwrap();
        kids.push(std::rc::Rc::new(Element::Rect(RectElem {
            x: 10.0, y: 20.0, width: 30.0, height: 40.0, rx: 0.0, ry: 0.0, fill: white(), stroke: None,
            common: CommonProps { id: Some("m1".into()), ..CommonProps::default() },
            fill_gradient: None, stroke_gradient: None })));
        kids.push(std::rc::Rc::new(Element::Live(LiveVariant::Reference(ReferenceElem {
            target: ElementRef("m1".into()), transform: None, fill: white(), stroke: None,
            common: CommonProps::default() }))));
        let e = jas_engine_new();
        unsafe { &*e }.replace_document(doc);
        let mut p = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut p);
        let fills = p.commands().iter().filter(|c| matches!(c, Command::FillRect { rect, .. } if rect.x == 10.0 && rect.y == 20.0)).count();
        // The rect, and the reference, resolved, as the rect it draws.
        assert_eq!(fills, 2, "the reference paints its target: {:?}", p.commands());
        unsafe { jas_engine_free(e) };
    }

    /// The frame paints a live shape with its curves: a union of two crossing
    /// circles is curves alone, and no store value makes corners of them.
    #[test]
    fn a_frame_paints_live_geometry_with_its_curves() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::geometry::element::PathCommand;
        use crate::painter::recording::{Command, RecordingPainter};
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:jas="urn:jas:1" viewBox="0 0 200 120" width="200" height="120"><g inkscape:groupmode="layer" inkscape:label="Layer 1"><g data-jas-live="compound_shape" data-jas-operation="union" fill="rgb(0,255,0)" stroke="none"><circle cx="60" cy="60" r="40" fill="rgb(0,0,255)" stroke="none"/><circle cx="110" cy="60" r="40" fill="rgb(0,0,255)" stroke="none"/></g></g></svg>"#;
        let e = jas_engine_new();
        unsafe { &*e }.replace_document(crate::geometry::svg::try_svg_to_document(svg).unwrap());
        unsafe { &*e }.with_store_mut(|s| s.set("boolean_precision", serde_json::json!(5.0)));
        let mut p = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut p);
        let drawn: Vec<_> = p.commands().iter().filter_map(|c| match c { Command::FillPath { path, .. } => Some(path.clone()), _ => None }).collect();
        assert_eq!(drawn.len(), 1, "{:?}", p.commands());
        let curves = drawn[0].iter().filter(|c| matches!(c, PathCommand::CurveTo { .. })).count();
        assert_eq!(curves, 8, "three and a bit of each circle: {:?}", drawn[0]);
        assert!(!drawn[0].iter().any(|c| matches!(c, PathCommand::LineTo { .. })), "{:?}", drawn[0]);
        unsafe { jas_engine_free(e) };
    }

    #[test]
    fn a_frame_draws_the_document_then_the_overlay_on_top() {
        // ⭐ ROW EK: the ONE crate-level counter lock. This test reaches an
        // export, and every export records a crossing on the process-global
        // counters -- so it races `ffi_instr`'s tests unless it takes this.
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::painter::recording::RecordingPainter;

        let e = jas_engine_new();
        seed(e);

        // No tool yet: a frame is exactly a document.
        let mut bare = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut bare);
        let doc_only = bare.commands().len();
        assert!(doc_only > 0, "the seeded rect must draw");

        // Now a marquee is in flight.
        unsafe {
            jas_set_tool(e, 0);
            jas_pointer_event(e, KIND_PRESS, 10.0, 20.0, 0);
            jas_pointer_event(e, KIND_MOVE, 140.0, 120.0, MOD_DRAGGING);
        }
        let mut framed = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut framed);
        let cmds = framed.commands().to_vec();

        assert!(cmds.len() > doc_only,
                "the frame must carry MORE than the document: {} vs {}",
                cmds.len(), doc_only);
        // ⛔ AND ON TOP, NOT UNDERNEATH. An overlay painted first is an overlay
        // the document covers -- a frame that looks right in a display list and
        // wrong on a screen.
        assert_eq!(&cmds[..doc_only], &bare.commands()[..doc_only],
                   "the document half is unchanged and comes FIRST");
        unsafe { jas_engine_free(e) };
    }

    /// ⭐ THE TYPE TOOL TYPES. The 10-20 feel sitting, finding 3: all ten of
    /// his clicks on the Type button answered `unchanged`, because no shell
    /// tool answered `type`, so he could not place a caret or type a word.
    /// Through the exports a shell calls: select it, click empty canvas, type
    /// two keys, and the document holds a text that says what was typed.
    #[test]
    fn the_type_tool_places_a_text_and_takes_the_keys_typed() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed(e);
        let texts = |e: *mut JasEngine| -> Vec<String> {
            unsafe { &*e }.with_model(|m| {
                fn walk(el: &crate::geometry::element::Element, out: &mut Vec<String>) {
                    if let crate::geometry::element::Element::Text(t) = el { out.push(t.content()); }
                    for c in el.children().unwrap_or(&[]) { walk(c, out); }
                }
                let mut out = vec![];
                for l in &m.document().layers { walk(l, &mut out); }
                out
            })
        };
        assert!(texts(e).is_empty(), "control: the seed holds no text");
        let ty = TOOL_IDS.iter().position(|t| *t == "type").expect("the Type tool is a shell tool");
        assert_eq!(unsafe { jas_set_tool(e, ty) }, JasStatus::Ok, "the Type tool builds in this engine");
        unsafe {
            // Empty canvas, clear of the seeded rect at (20,30)+100x80.
            jas_pointer_event(e, KIND_PRESS, 300.0, 300.0, 0);
            jas_pointer_event(e, KIND_RELEASE, 300.0, 300.0, 0);
        }
        // The route a shell's `{"key": …}` ends in (`ffi::dispatch_key`).
        for k in ['H', 'i'] {
            assert_eq!(unsafe { jas_key_event(e, k as u32, 0) }, JasStatus::Ok, "the key {k} reached the tool");
        }
        assert_eq!(texts(e), vec!["Hi".to_string()], "one text, holding what was typed");
        // The caret keys (#596's named gaps): Left, Home and End move the
        // caret the next key types at.
        let typed = |e: *mut JasEngine, key: u32, ch: char| unsafe {
            assert_eq!(jas_key_event(e, key, 0), JasStatus::Ok, "the caret key {key:#x} reached the tool");
            assert_eq!(jas_key_event(e, ch as u32, 0), JasStatus::Ok);
        };
        typed(e, KEY_ARROW_LEFT, 'X');
        assert_eq!(texts(e), vec!["HXi".to_string()], "Left moved the caret back one");
        typed(e, KEY_HOME, 'A');
        assert_eq!(texts(e), vec!["AHXi".to_string()], "Home moved it to the start");
        typed(e, KEY_END, 'Z');
        assert_eq!(texts(e), vec!["AHXiZ".to_string()], "End moved it to the end");
        typed(e, KEY_ARROW_RIGHT, 'Y');
        assert_eq!(texts(e), vec!["AHXiZY".to_string()], "Right at the end stays at the end");
        unsafe { jas_engine_free(e) };
    }

    /// ⭐ THE FRAME DRAWS THE VIEW. The 10-20 feel sitting, findings 1 and 11:
    /// a Hand drag moved the pointer's hit mapping and not the picture, and
    /// zoom and fit changed nothing he could see, because this frame drew in
    /// document space while every tool converts the pointer through the view
    /// (`yaml_tool::pointer_event_payload`). The web canvas's law
    /// (`app_state.rs`, `translate(view_offset) . scale(zoom)` around
    /// `render::render`, restored before the tool overlay): the document and
    /// the selection draw under the view; the tool's overlay draws after the
    /// pop, in viewport pixels, because a tool's state is already in them.
    #[test]
    fn a_frame_draws_the_document_and_selection_under_the_view_and_the_overlay_outside_it() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::painter::recording::{Command, RecordingPainter};

        let e = jas_engine_new();
        seed(e);
        // The identity view pushes nothing: a frame is exactly what it was, so
        // no baseline frozen at the identity view can move.
        let mut identity = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut identity);
        assert!(!identity.commands().iter().any(|c| matches!(c, Command::PushState { .. })),
                "the seeded rect draws no state of its own, so a push here is the view's");

        // The sitting's own pan, (+32, -12) DIPs, at a zoom that is not 1.
        unsafe { &*e }.with_model_mut(|m| {
            m.view_offset_x = 32.0;
            m.view_offset_y = -12.0;
            m.zoom_level = 1.5;
        });
        unsafe {
            jas_set_tool(e, 0);
            jas_pointer_event(e, KIND_PRESS, 10.0, 20.0, 0);
            jas_pointer_event(e, KIND_MOVE, 140.0, 120.0, MOD_DRAGGING);
        }
        let mut framed = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut framed);
        let cmds = framed.commands();
        let Some(Command::PushState { transform: t }) = cmds.first() else {
            panic!("the frame must open with the view: {:?}", cmds.first());
        };
        assert_eq!((t.a, t.b, t.c, t.d, t.e, t.f), (1.5, 0.0, 0.0, 1.5, 32.0, -12.0),
                   "translate(view_offset) . scale(zoom), as the web canvas pushes it");
        // The document between the push and its pop is the identity frame's.
        let n = identity.commands().len();
        assert_eq!(&cmds[1..=n], identity.commands(), "the document draws unchanged, inside the view");
        assert!(matches!(cmds[n + 1], Command::PopState), "the view closes after the document: {:?}", cmds[n + 1]);
        assert!(cmds.len() > n + 2, "the marquee draws after the pop, in viewport pixels");
        unsafe { jas_engine_free(e) };
    }

    /// ⭐ THE FRAME DRAWS THE ARTBOARD. The 10-20 feel sitting, finding 11: no
    /// artboard was drawn, so Align To: Artboard moved shapes to an edge he
    /// could not see. The web canvas's layers (`render::render`, layers 2 and
    /// 5): each artboard's fill BEFORE the document (a Transparent one shows
    /// white, `artboard_fill_css`), its 1 px rgb(48,48,48) border AFTER it, so
    /// no element covers the edge; both under the view.
    #[test]
    fn a_frame_fills_the_artboard_under_the_document_and_borders_it_above() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::geometry::element::Color;
        use crate::painter::recording::{Command, RecordingPainter};
        use crate::painter::{Brush, Rect};

        let e = jas_engine_new();
        seed(e);
        let ab = unsafe { &*e }.with_model(|m| m.document().artboards.clone());
        assert_eq!(ab.len(), 1, "the seeded document carries the invariant's one artboard");
        let r = Rect { x: ab[0].x, y: ab[0].y, w: ab[0].width, h: ab[0].height };
        assert_eq!((r.w, r.h), (612.0, 792.0), "the default artboard, which no rect of the seed fills");
        let mut p = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut p);
        let cmds = p.commands();
        let fill = cmds.iter().position(|c| matches!(c,
            Command::FillRect { rect, brush: Brush::Solid(col), .. } if *rect == r && *col == Color::rgb(1.0, 1.0, 1.0)));
        let rect = cmds.iter().position(|c| matches!(c,
            Command::FillRect { rect, .. } if (rect.x, rect.y, rect.w, rect.h) == (20.0, 30.0, 100.0, 80.0)));
        let border = cmds.iter().position(|c| matches!(c,
            Command::StrokeRect { rect, brush: Brush::Solid(col), stroke, .. }
                if *rect == r && *col == Color::from_hex("303030").unwrap() && stroke.width == 1.0));
        let (Some(fill), Some(rect), Some(border)) = (fill, rect, border) else {
            panic!("the artboard fill {fill:?}, the seeded rect {rect:?} and the artboard border {border:?} must all draw: {cmds:?}");
        };
        assert!(fill < rect && rect < border, "fill {fill} < document {rect} < border {border}");
        unsafe { jas_engine_free(e) };
    }

    /// CANVAS.md, layers 4 to 8: the frame had the borders only, so an artboard
    /// had no name on the canvas, and nothing showed which ones the panel's
    /// buttons work on (the sitting of 2027-01-02).
    #[test]
    fn a_frame_shows_the_names_the_bleed_and_the_marks_of_the_artboards() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::painter::recording::{Command, RecordingPainter};
        use crate::painter::{Brush, TextRun};

        let e = jas_engine_new();
        seed(e);
        let engine = unsafe { &*e };
        // (what, where, width, dash, colour) of each thing that stands over the drawing.
        let about = || {
            let mut p = RecordingPainter::new();
            emit_frame(engine, &mut p);
            let at = |n: f64| (n * 100.0).round() / 100.0;
            let hex = |b: &Brush| match b { Brush::Solid(c) => c.to_hex(), _ => "?".into() };
            let all: Vec<String> = p.commands().iter().filter_map(|c| match c {
                Command::StrokeRect { rect: r, brush, stroke, paint_alpha } =>
                    Some(format!("rect {} {} {} {} pen {} {:?} {} {paint_alpha}", at(r.x), at(r.y), at(r.w), at(r.h), stroke.width, stroke.dash, hex(brush))),
                Command::StrokePath { path, brush, .. } if hex(brush) == "969696" => Some(format!("lines {}", path.len())),
                Command::DrawTextRun { run: TextRun::FastRun { text, size, x, y, .. }, brush, .. } => Some(format!("text {text:?} {size} {x} {y} {}", hex(brush))),
                _ => None,
            }).collect();
            all
        };
        let id = engine.with_model(|m| m.document().artboards[0].id.clone());
        let border = "rect 0 0 612 792 pen 1 [] 303030 1".to_string();
        let name = "text \"1  Artboard 1\" 11 0 -5.75 c8c8c8".to_string();
        assert_eq!(about(), [border.clone(), name.clone()]);
        engine.with_model_mut(|m| {
            let mut d = m.document().clone();
            (d.document_setup.bleed_top, d.document_setup.bleed_left) = (10.0, 20.0);
            let ab = &mut d.artboards[0];
            (ab.show_center_mark, ab.show_cross_hairs, ab.show_video_safe_areas) = (true, true, true);
            m.set_document_for_test(d);
        });
        engine.with_store_mut(|s| s.init_panel("artboards", [("artboards_panel_selection".to_string(), serde_json::json!([id, "gone"]))].into()));
        assert_eq!(about(), [border, "rect -20 -10 632 802 pen 1 [4.0, 4.0] e50000 1".into(), "rect -1.5 -1.5 615 795 pen 2 [] 0078d7 0.95".into(),
            name, "lines 4".into(), "lines 4".into(), "rect 30.6 39.6 550.8 712.8 pen 1 [] 969696 1".into(),
            "rect 61.2 79.2 489.6 633.6 pen 1 [] 969696 1".into()]);
        unsafe { jas_engine_free(e) };
    }

    /// CANVAS.md, "Views of a part": all faded, and the isolated container once more in full.
    #[test]
    fn a_frame_fades_what_is_not_isolated_in_the_layers_panel() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::painter::recording::{Command, RecordingPainter};

        let e = jas_engine_new();
        seed(e);
        let engine = unsafe { &*e };
        let drawn = || {
            let mut p = RecordingPainter::new();
            emit_frame(engine, &mut p);
            let all: Vec<f64> = p.commands().iter().filter_map(|c| match c {
                Command::PushGroup { .. } => panic!("each paint is faded by itself, not the drawing as one"),
                Command::FillRect { rect, paint_alpha, .. } if (rect.w, rect.h) == (100.0, 80.0) => Some(*paint_alpha),
                _ => None,
            }).collect();
            all
        };
        assert_eq!(drawn(), [1.0]);
        engine.with_model_mut(|m| m.isolation_stack = vec![vec![0]]);
        assert_eq!(drawn(), [0.15, 1.0]);
        unsafe { jas_engine_free(e) };
    }

    /// ⭐ A CLICKED ELEMENT SHOWS ITS ANCHOR POINTS. Found by the first
    /// hand-test of the Windows app, 2026-10-10: *"Anchor points do not show selection."* The
    /// frame drew the document and the tool's overlay and never the selection
    /// highlight, which lived only in the web canvas. Driven through the same
    /// exports the shell calls: click the seeded 100x80 rect at (20,30), and the
    /// frame must carry a square at each corner -- after the document, so on top.
    #[test]
    fn a_clicked_rect_shows_its_anchor_squares_in_the_frame() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::painter::recording::{Command, RecordingPainter};
        use crate::tool_consts::HANDLE_DRAW_SIZE;

        let e = jas_engine_new();
        seed(e);
        let mut bare = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut bare);
        let doc_only = bare.commands().len();

        unsafe {
            assert_eq!(jas_set_tool(e, 0), JasStatus::Ok);
            jas_pointer_event(e, KIND_PRESS, 60.0, 60.0, 0);
            jas_pointer_event(e, KIND_RELEASE, 60.0, 60.0, 0);
        }
        assert_eq!(unsafe { &*e }.with_model(|m| m.document().selection.len()), 1,
                   "the click selected the rect");
        let mut framed = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut framed);
        let cmds = framed.commands();
        assert_eq!(&cmds[..doc_only], bare.commands(), "the document comes first, unchanged");
        let h = HANDLE_DRAW_SIZE / 2.0;
        let mut corners: Vec<(f64, f64)> = cmds[doc_only..].iter().filter_map(|c| match c {
            Command::FillRect { rect, .. } if rect.w == HANDLE_DRAW_SIZE && rect.h == HANDLE_DRAW_SIZE =>
                Some((rect.x + h, rect.y + h)),
            _ => None,
        }).collect();
        corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(corners, vec![(20.0, 30.0), (20.0, 110.0), (120.0, 30.0), (120.0, 110.0)],
                   "one anchor square per corner, on top of the document");
        unsafe { jas_engine_free(e) };
    }

    /// ⭐ THE ANCHOR SQUARES ARE A FIXED SCREEN SIZE (the Captain's ruling, 10-30
    /// feel sitting, finding 9): the frame draws them under the view, so at
    /// zoom 2 each is HALF `HANDLE_DRAW_SIZE` in document units -- the view's
    /// zoom is what reaches the overlay, not a constant.
    #[test]
    fn the_frames_anchor_squares_are_divided_by_the_zoom() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::painter::recording::{Command, RecordingPainter};
        use crate::tool_consts::HANDLE_DRAW_SIZE;

        let e = jas_engine_new();
        seed(e);
        unsafe {
            assert_eq!(jas_set_tool(e, 0), JasStatus::Ok);
            jas_pointer_event(e, KIND_PRESS, 60.0, 60.0, 0);
            jas_pointer_event(e, KIND_RELEASE, 60.0, 60.0, 0);
        }
        assert_eq!(unsafe { &*e }.with_model(|m| m.document().selection.len()), 1,
                   "the click selected the rect");
        unsafe { &*e }.with_model_mut(|m| m.zoom_level = 2.0);
        let mut framed = RecordingPainter::new();
        emit_frame(unsafe { &*e }, &mut framed);
        let s = HANDLE_DRAW_SIZE / 2.0;
        let squares = framed.commands().iter().filter(|c| matches!(c,
            Command::FillRect { rect, .. } if rect.w == s && rect.h == s)).count();
        assert_eq!(squares, 4, "four anchor squares of {s} document units at zoom 2");
        let unscaled = framed.commands().iter().filter(|c| matches!(c,
            Command::FillRect { rect, .. } if rect.w == HANDLE_DRAW_SIZE && rect.h == HANDLE_DRAW_SIZE)).count();
        assert_eq!(unscaled, 0, "no square kept the zoom-1 size");
        unsafe { jas_engine_free(e) };
    }

    /// THE TOOLBAR SEAM: the workspace names a tool, the pointer drives one,
    /// and they must be the same tool.
    #[test]
    fn a_state_tool_name_maps_to_its_shell_tool() {
        let idx = |id: &str| TOOL_IDS.iter().position(|t| *t == id);
        for name in ["selection", "rect", "pen", "lasso", "hand", "artboard"] {
            assert_eq!(selectable_index(name), idx(name), "{name}");
        }
        assert_eq!(selectable_index("add_anchor"), idx("add_anchor_point"));
        assert_eq!(selectable_index("delete_anchor"), idx("delete_anchor_point"));
        // The Type tool is a shell tool since 2026-10-20 (the 10-20 feel
        // sitting, finding 3: he could not select it, so he could not type).
        assert_eq!(selectable_index("type"), idx("type"));
        assert!(idx("type").is_some(), "the Type tool is selectable");
        assert_eq!(selectable_index("no_such_tool"), None);
    }

    #[test]
    fn writing_active_tool_swaps_the_pointer_tool() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed(e);
        let engine = unsafe { &*e };
        assert_eq!(unsafe { jas_set_tool(e, 0) }, JasStatus::Ok);
        engine.set_active_tool_state("rect");
        assert_eq!(sync_tool_to_state(engine), ToolSync::Switched);
        let rect = TOOL_IDS.iter().position(|t| *t == "rect").unwrap();
        assert_eq!(engine.tool_slot().as_ref().map(|(i, _)| *i), Some(rect));
        // And it DRAWS: a drag on empty canvas now makes a rect.
        let before = engine.with_document(|d| d.layers[0].children().map_or(0, |c| c.len()));
        unsafe {
            jas_pointer_event(e, KIND_PRESS, 200.0, 150.0, 0);
            jas_pointer_event(e, KIND_MOVE, 260.0, 190.0, MOD_DRAGGING);
            jas_pointer_event(e, KIND_RELEASE, 260.0, 190.0, 0);
        }
        let after = engine.with_document(|d| d.layers[0].children().map_or(0, |c| c.len()));
        assert_eq!(after, before + 1, "the rect tool drew a rect");
        // Unchanged again: a second sync does nothing.
        assert_eq!(sync_tool_to_state(engine), ToolSync::Same);
        unsafe { jas_engine_free(e) };
    }

    #[test]
    fn a_name_no_tool_answers_leaves_the_pointer_tool_alone() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        let engine = unsafe { &*e };
        assert_eq!(unsafe { jas_set_tool(e, 0) }, JasStatus::Ok);
        // A name no tool answers (Type on a Path was this arm's subject until
        // 2026-11-12, when it became a shell tool: STATUS-flask 865).
        engine.set_active_tool_state("no_such_tool");
        assert_eq!(sync_tool_to_state(engine), ToolSync::Refused);
        assert_eq!(engine.tool_slot().as_ref().map(|(i, _)| *i), Some(0));
        assert_eq!(engine.active_tool_state().as_deref(), Some("selection"), "written back");
        unsafe { jas_engine_free(e) };
    }

    /// Type on a Path is a shell tool (2026-11-12, measured refused on Windows
    /// in STATUS-flask 865): the toolbar popover's pick writes `type_on_path`,
    /// and the pointer now drives it rather than writing the old tool back.
    #[test]
    fn type_on_a_path_is_a_shell_tool() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        let engine = unsafe { &*e };
        assert_eq!(unsafe { jas_set_tool(e, 0) }, JasStatus::Ok);
        engine.set_active_tool_state("type_on_path");
        assert_eq!(sync_tool_to_state(engine), ToolSync::Switched);
        assert_eq!(engine.tool_slot().as_ref().map(|(i, _)| TOOL_IDS[*i]), Some("type_on_path"));
        assert_eq!(engine.active_tool_state().as_deref(), Some("type_on_path"), "not written back");
        unsafe { jas_engine_free(e) };
    }

    /// The coupling a KEY must honour too (W5-3a): `P` switches through the
    /// same switch, so the toolbar's checked button follows a keyboard switch.
    #[test]
    fn a_tool_key_writes_active_tool() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        assert_eq!(unsafe { jas_set_tool(e, 0) }, JasStatus::Ok);
        assert_eq!(unsafe { &*e }.active_tool_state().as_deref(), Some("selection"));
        assert_eq!(unsafe { jas_key_event(e, 'p' as u32, 0) }, JasStatus::Ok);
        assert_eq!(unsafe { &*e }.active_tool_state().as_deref(), Some("pen"),
                   "a key switch lights the pen button, not the old one");
        assert_eq!(unsafe { &*e }.tool_slot().as_ref().map(|(i, _)| TOOL_IDS[*i]), Some("pen"));
        unsafe { jas_engine_free(e) };
    }

    /// The other direction: a tool picked by index is the toolbar's checked one.
    #[test]
    fn jas_set_tool_writes_active_tool() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        let pen = TOOL_IDS.iter().position(|t| *t == "pen").unwrap();
        assert_eq!(unsafe { jas_set_tool(e, pen) }, JasStatus::Ok);
        assert_eq!(unsafe { &*e }.active_tool_state().as_deref(), Some("pen"));
        let add = TOOL_IDS.iter().position(|t| *t == "add_anchor_point").unwrap();
        assert_eq!(unsafe { jas_set_tool(e, add) }, JasStatus::Ok);
        assert_eq!(unsafe { &*e }.active_tool_state().as_deref(), Some("add_anchor"),
                   "written in the WORKSPACE's name, the one the toolbar binds");
        unsafe { jas_engine_free(e) };
    }

    /// W5-2: IDLE MOTION IS SAFE FOR EVERY TOOL. The shell is about to forward
    /// unpressed moves (`MOD_DRAGGING` clear), so every tool the shell can
    /// select must take them without touching the document: not its elements,
    /// not its selection, not its journal. Measured over ALL of `TOOL_IDS`, over
    /// the seeded rect and off it, because a census READ of each tool's
    /// `on_mousemove` (W4 §3) is not a measurement.
    #[test]
    fn an_unpressed_move_changes_no_tools_document() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let snapshot = |e: *mut JasEngine| unsafe { &*e }.with_model(|m| (
            crate::geometry::test_json::document_to_test_json(m.document()),
            m.journal().len(),
            m.journal_head(),
        ));
        let mut moved = Vec::new();
        for i in 0..TOOL_IDS.len() {
            let e = jas_engine_new();
            seed(e);
            assert_eq!(unsafe { jas_set_tool(e, i) }, JasStatus::Ok, "{}", TOOL_IDS[i]);
            let before = snapshot(e);
            for (x, y) in [(5.0, 5.0), (40.0, 50.0), (70.0, 70.0), (300.0, 200.0), (60.0, 40.0)] {
                assert_eq!(unsafe { jas_pointer_event(e, KIND_MOVE, x, y, 0) }, JasStatus::Ok);
            }
            if snapshot(e) != before {
                moved.push(TOOL_IDS[i]);
            }
            unsafe { jas_engine_free(e) };
        }
        assert!(TOOL_IDS.len() >= 27, "the census covers every selectable tool: {}", TOOL_IDS.len());
        assert!(moved.is_empty(), "an UNPRESSED move changed the document under: {moved:?}");
    }

    /// W5-2: and idle motion is what class B needs. The pen draws a rubber band
    /// from its last anchor to the pointer while NO button is down
    /// (`pen.yaml`'s `on_mousemove` sets `mouse_x/y` unguarded), so after one
    /// placed anchor the overlay must FOLLOW an unpressed pointer.
    #[test]
    fn the_pen_rubber_band_follows_an_unpressed_pointer() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::painter::recording::RecordingPainter;
        let pen = TOOL_IDS.iter().position(|t| *t == "pen").expect("pen is selectable");
        let e = jas_engine_new();
        seed(e);
        let frame = |e: *mut JasEngine| {
            let mut p = RecordingPainter::new();
            emit_frame(unsafe { &*e }, &mut p);
            format!("{:?}", p.commands())
        };
        unsafe {
            assert_eq!(jas_set_tool(e, pen), JasStatus::Ok);
            jas_pointer_event(e, KIND_PRESS, 200.0, 20.0, 0);
            jas_pointer_event(e, KIND_RELEASE, 200.0, 20.0, 0);
            jas_pointer_event(e, KIND_MOVE, 250.0, 150.0, 0);
        }
        let at_a = frame(e);
        unsafe { jas_pointer_event(e, KIND_MOVE, 320.0, 60.0, 0) };
        let at_b = frame(e);
        assert_ne!(at_a, at_b, "the pen's overlay must follow an unpressed pointer");
        // And back: the overlay is a function of where the pointer IS, not of
        // how many moves arrived.
        unsafe { jas_pointer_event(e, KIND_MOVE, 250.0, 150.0, 0) };
        assert_eq!(frame(e), at_a, "the same pointer position draws the same overlay");
        unsafe { jas_engine_free(e) };
    }

    /// The index of the engine's active tool, or None before one is built.
    fn active_tool(e: *mut JasEngine) -> Option<usize> {
        unsafe { &*e }.tool_slot().as_ref().map(|(i, _)| *i)
    }

    fn tool_at(id: &str) -> usize {
        TOOL_IDS.iter().position(|t| *t == id).unwrap_or_else(|| panic!("`{id}` is selectable"))
    }

    /// W5-3a: a bare letter resolves through `workspace/shortcuts.yaml` in the
    /// CORE and selects its tool, exactly as the web keyboard path does
    /// (`resolve_key` → `select_tool`). `P` is the pen, `Shift+V` interior
    /// selection; a modifier the table does not bind selects nothing.
    #[test]
    fn a_tool_shortcut_selects_its_tool() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let e = jas_engine_new();
        seed(e);
        unsafe {
            assert_eq!(jas_key_event(e, 'p' as u32, 0), JasStatus::Ok);
            assert_eq!(active_tool(e), Some(tool_at("pen")));
            assert_eq!(jas_key_event(e, 'V' as u32, MOD_SHIFT), JasStatus::Ok);
            assert_eq!(active_tool(e), Some(tool_at("interior_selection")));
            assert_eq!(jas_key_event(e, '=' as u32, 0), JasStatus::Ok, "a routing id maps to its tool");
            assert_eq!(active_tool(e), Some(tool_at("add_anchor_point")));
            // Unbound: Alt+P, and a key the table does not name. NOT handled,
            // and the tool does not move, so the shell may let the key fall through.
            assert_eq!(jas_key_event(e, 'p' as u32, MOD_ALT), JasStatus::UnknownVerb);
            assert_eq!(jas_key_event(e, 'j' as u32, 0), JasStatus::UnknownVerb);
            assert_eq!(active_tool(e), Some(tool_at("add_anchor_point")));
            jas_engine_free(e);
        }
    }

    /// W5-3c, his finding 2026-10-10 ("Ctrl-Z is not working"): a COMMAND chord
    /// resolves through `shortcuts.yaml` in the core like a tool letter does.
    /// Ctrl+Z undoes a drag that moved the rect, back to the document byte for
    /// byte; Ctrl+Shift+Z redoes it, back to the moved document byte for byte.
    /// A Ctrl chord through the shell's key door (`jas_dispatch_action` with
    /// `{"key", "mods"}`), the path a shell takes.
    fn chord(e: *mut JasEngine, key: &str, shift: bool) {
        let req = serde_json::json!({"key": key, "mods": {"ctrl": true, "shift": shift}}).to_string();
        unsafe {
            let r = crate::ffi::jas_dispatch_action(e, req.as_ptr(), req.len());
            crate::ffi::jas_free(r);
        }
    }

    #[test]
    fn ctrl_z_undoes_a_move_and_ctrl_shift_z_redoes_it() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let doc = |e: *mut JasEngine| unsafe { &*e }.with_document(|d| {
            crate::geometry::test_json::document_to_test_json(d)
        });
        let e = jas_engine_new();
        seed(e);
        // The oracle is the document after a plain CLICK: the selection is a
        // non-journaled channel (OP_LOG), so undo restores the geometry and
        // leaves the selection the click made.
        unsafe {
            jas_set_tool(e, 0);
            jas_pointer_event(e, KIND_PRESS, 60.0, 60.0, 0);
            jas_pointer_event(e, KIND_RELEASE, 60.0, 60.0, 0);
        }
        let before = doc(e);
        unsafe {
            jas_pointer_event(e, KIND_PRESS, 60.0, 60.0, 0);
            jas_pointer_event(e, KIND_MOVE, 110.0, 90.0, MOD_DRAGGING);
            jas_pointer_event(e, KIND_RELEASE, 110.0, 90.0, 0);
        }
        let moved = doc(e);
        assert_ne!(moved, before, "the control: the drag moved the rect");
        unsafe {
            // Through the shell's key door: Undo / Redo run their actions'
            // YAML there (`doc.op`, STATUS-jas item 36), not in this function.
            chord(e, "z", false);
            assert_eq!(doc(e), before, "Ctrl+Z restores the document");
            chord(e, "Z", true);
            assert_eq!(doc(e), moved, "Ctrl+Shift+Z restores the move");
            // A chord the table binds to something the engine does not do yet is
            // NOT handled, and changes nothing.
            assert_eq!(jas_key_event(e, 'n' as u32, MOD_CMD), JasStatus::UnknownVerb);
            assert_eq!(doc(e), moved);
            jas_engine_free(e);
        }
    }

    /// W5-3a: EVERY `select_tool` target in `shortcuts.yaml` either maps to a
    /// selectable tool or is declared not selectable from the shell. A target
    /// added tomorrow that maps to neither reds here, rather than doing nothing
    /// when its key is pressed on Windows.
    #[test]
    fn every_tool_shortcut_maps_to_a_selectable_tool_or_is_declared() {
        let bundle = crate::interpreter::workspace::Workspace::load()
            .expect("the compiled workspace loads");
        let shortcuts = bundle.data().get("shortcuts").and_then(|v| v.as_array()).expect("a shortcuts table");
        let mut targets = 0;
        let mut unmapped = Vec::new();
        for s in shortcuts {
            if s["action"] != "select_tool" { continue; }
            let id = s["params"]["tool"].as_str().expect("a tool id");
            targets += 1;
            if selectable_index(id).is_none() && !KEY_NOT_SELECTABLE.contains(&id) {
                unmapped.push(id.to_string());
            }
        }
        assert!(targets >= 25, "the table names its tools: {targets}");
        assert!(unmapped.is_empty(), "select_tool targets with no tool and no declaration: {unmapped:?}");
        for id in KEY_NOT_SELECTABLE {
            assert!(selectable_index(id).is_none(), "`{id}` is declared not selectable but IS: drop it from the list");
        }
    }

    /// flask STATUS §277: Delete and Backspace delete the selection, as
    /// `shortcuts.yaml` binds them (`delete_selection`) and the web keyboard
    /// does. Before this the engine sent them ONLY to the active tool, whose
    /// YAML has no Delete branch, so Ctrl+A then Delete on Windows deleted
    /// nothing, and a following close did not prompt. The deletion is ONE undo
    /// step and makes the document modified. With nothing selected the key
    /// changes nothing and is not handled.
    #[test]
    fn delete_and_backspace_delete_the_selection_as_one_undo_step() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let doc = |e: *mut JasEngine| unsafe { &*e }.with_document(|d| {
            crate::geometry::test_json::document_to_test_json(d)
        });
        // The shell's key door (`jas_dispatch_action` with `{"key"}`), which runs
        // Delete and Backspace as the action `delete_selection`, its YAML.
        let key = |e: *mut JasEngine, name: &str| -> String {
            let req = format!(r#"{{"key":"{name}"}}"#);
            unsafe {
                let r = crate::ffi::jas_dispatch_action(e, req.as_ptr(), req.len());
                let s = String::from_utf8_lossy(std::slice::from_raw_parts(r.ptr, r.len)).into_owned();
                crate::ffi::jas_free(r);
                s
            }
        };
        for name in ["Delete", "Backspace"] {
            let e = jas_engine_new();
            seed(e);
            unsafe {
                jas_set_tool(e, 0);
                // Nothing selected: the key changes nothing and leaves no undo step.
                let empty = doc(e);
                let _ = key(e, name);
                assert_eq!(doc(e), empty, "{name}, nothing selected");
                assert_eq!(crate::ffi::jas_document_modified(e), 0, "{name}, nothing selected: no edit");
                assert!(!(&*e).with_model_mut(|m| m.can_undo()), "{name}, nothing selected: no undo step");
                jas_pointer_event(e, KIND_PRESS, 60.0, 60.0, 0);
                jas_pointer_event(e, KIND_RELEASE, 60.0, 60.0, 0);
                assert_eq!(jas_selection_len(e), 1, "the control: the click selected the rect");
                let before = doc(e);
                let _ = key(e, name);
                assert_eq!(jas_selection_len(e), 0, "{name}: the selection is empty");
                assert_ne!(doc(e), before, "{name}: the rect is gone");
                assert!(!doc(e).contains("\"rect\""), "{name}: no rect remains: {}", doc(e));
                assert_eq!(crate::ffi::jas_document_modified(e), 1, "{name}: an edit");
                chord(e, "z", false);
                assert!(doc(e).contains("\"rect\""), "{name}: Ctrl+Z brings the rect back");
                jas_engine_free(e);
            }
        }
    }

    /// A dialog a TOOL opens reaches the engine's store (flask STATUS §283,
    /// §285): an Alt-held click without a drag opens the transform tool's
    /// options dialog (`scale.yaml`, `rotate.yaml`, `shear.yaml`). The tool's
    /// handlers run on its own private store, so before this its `open_dialog`
    /// resolved against no dialog table and was dropped. The control: the same
    /// click without Alt opens nothing. Scale was the only tool driven until
    /// 2026-10-15; Rotate and Shear share its shape and are driven here too.
    #[test]
    fn a_tool_opened_dialog_reaches_the_engine() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let open = |tool: &str, mods: u32| -> String {
            let e = jas_engine_new();
            seed(e);
            unsafe {
                jas_set_tool(e, 0);
                jas_pointer_event(e, KIND_PRESS, 60.0, 60.0, 0);
                jas_pointer_event(e, KIND_RELEASE, 60.0, 60.0, 0);
                assert_eq!(jas_set_tool(e, selectable_index(tool).expect(tool)), JasStatus::Ok);
                assert_eq!(jas_pointer_event(e, KIND_PRESS, 80.0, 80.0, mods), JasStatus::Ok);
                assert_eq!(jas_pointer_event(e, KIND_RELEASE, 80.0, 80.0, mods), JasStatus::Ok);
                let b = crate::ffi::jas_dialog_plan(e, 380, 640);
                let plan = String::from_utf8_lossy(std::slice::from_raw_parts(b.ptr, b.len)).into_owned();
                crate::ffi::jas_free(b);
                jas_engine_free(e);
                plan
            }
        };
        for tool in ["scale", "rotate", "shear"] {
            let plain = open(tool, 0);
            assert!(plain.starts_with(r#"{"open":false"#), "{tool}: the control, no Alt, no dialog: {plain}");
            let alt = open(tool, MOD_ALT);
            let id = format!(r#""id":"{tool}_options""#);
            assert!(alt.contains(&id) && alt.contains(r#""open":true"#), "{tool}: {alt}");
        }
    }

    /// Rotate Options works about the point an Alt+click gave it; opened from
    /// the toolbar it works about the middle of the selection, (70, 70), also
    /// after a click with the tool, whose point is the tool's alone. Driven: a
    /// click or an Alt+click at (300, 200), OK at +90, and the transform's fixed
    /// point.
    #[test]
    fn rotate_options_works_about_the_point_it_was_opened_for() {
        let _counters = crate::ffi_instr::test_lock::lock();
        for (alt, about) in [(true, (300.0, 200.0)), (false, (70.0, 70.0))] {
            let e = jas_engine_new();
            seed(e);
            unsafe {
                jas_set_tool(e, 0);
                jas_pointer_event(e, KIND_PRESS, 60.0, 60.0, 0);
                jas_pointer_event(e, KIND_RELEASE, 60.0, 60.0, 0);
                assert_eq!(jas_set_tool(e, selectable_index("rotate").unwrap()), JasStatus::Ok);
                let mods = if alt { MOD_ALT } else { 0 };
                jas_pointer_event(e, KIND_PRESS, 300.0, 200.0, mods);
                jas_pointer_event(e, KIND_RELEASE, 300.0, 200.0, mods);
                if !alt {
                    crate::ffi::open_tool_dialog(&*e, "rotate_options", &serde_json::Map::new());
                }
                let ev = |json: &str| {
                    let b = crate::ffi::jas_dialog_event(e, json.as_ptr(), json.len());
                    let r = String::from_utf8_lossy(std::slice::from_raw_parts(b.ptr, b.len)).into_owned();
                    crate::ffi::jas_free(b);
                    r
                };
                let r = ev(r#"{"widget":"ro_angle","event":"commit","value":"90"}"#);
                assert!(!r.is_empty(), "the angle commit ran: {r}");
                let b = crate::ffi::jas_dialog_plan(e, 380, 640);
                let plan: serde_json::Value = serde_json::from_slice(std::slice::from_raw_parts(b.ptr, b.len)).unwrap();
                crate::ffi::jas_free(b);
                let leaves = plan["plan"]["leaves"].as_array().expect("Rotate Options is open").clone();
                let ok = leaves.iter().find(|l| l["type"] == "button" && l.to_string().contains("\"OK\""))
                    .expect("an OK button")["path"].clone();
                let r = ev(&serde_json::json!({"path": ok, "event": "click"}).to_string());
                assert!(r.contains(r#""dialog":null"#), "OK closed the dialog: {r}");
                let t = (&*e).with_model(|m| {
                    let el = m.document().get_element(&vec![0, 0]).expect("the rect");
                    el.common().transform.expect("OK applied a transform")
                });
                // The fixed point p of x -> M x + t: (I - M) p = t.
                let (a, b, c, d) = (1.0 - t.a, -t.b, -t.c, 1.0 - t.d);
                let det = a * d - b * c;
                let px = (d * t.e - c * t.f) / det;
                let py = (a * t.f - b * t.e) / det;
                assert!((px - about.0).abs() < 1e-6 && (py - about.1).abs() < 1e-6,
                    "alt {alt}: Rotate Options turned about ({px}, {py}), not {about:?}: {t:?}");
                jas_engine_free(e);
            }
        }
    }

    /// W5-3a: Escape reaches the active tool. The selection tool cancels its
    /// marquee on Escape (`selection.yaml`), so a drag that is escaped selects
    /// NOTHING on release, while the same drag unescaped selects the rect.
    #[test]
    fn escape_cancels_a_marquee() {
        let _counters = crate::ffi_instr::test_lock::lock();
        fn drag(escape: bool) -> usize {
            let e = jas_engine_new();
            seed(e);
            unsafe {
                jas_set_tool(e, 0);
                jas_pointer_event(e, KIND_PRESS, 5.0, 5.0, 0);
                jas_pointer_event(e, KIND_MOVE, 200.0, 200.0, MOD_DRAGGING);
                if escape {
                    assert_eq!(jas_key_event(e, KEY_ESCAPE, 0), JasStatus::Ok);
                }
                jas_pointer_event(e, KIND_RELEASE, 200.0, 200.0, 0);
                let n = jas_selection_len(e);
                jas_engine_free(e);
                n
            }
        }
        assert_eq!(drag(false), 1, "the control: an unescaped marquee selects the rect");
        assert_eq!(drag(true), 0, "an escaped marquee selects nothing");
    }

    /// ⛔ A COUNT CANNOT EXPRESS A REFUSAL, so a null engine does not return 0.
    #[test]
    fn the_selection_count_crosses_and_a_null_engine_is_not_zero() {
        // ⭐ ROW EK: the ONE crate-level counter lock. This test reaches an
        // export, and every export records a crossing on the process-global
        // counters -- so it races `ffi_instr`'s tests unless it takes this.
        let _counters = crate::ffi_instr::test_lock::lock();
        assert_eq!(unsafe { jas_selection_len(std::ptr::null_mut()) }, usize::MAX,
                   "0 there would read as 'nothing selected' about a session                     that does not exist");
        let e = jas_engine_new();
        seed(e);
        assert_eq!(unsafe { jas_selection_len(e) }, 0);
        unsafe {
            jas_set_tool(e, 0);
            jas_pointer_event(e, KIND_PRESS, 10.0, 20.0, 0);
            jas_pointer_event(e, KIND_MOVE, 140.0, 120.0, MOD_DRAGGING);
            jas_pointer_event(e, KIND_RELEASE, 140.0, 120.0, 0);
        }
        assert_eq!(unsafe { jas_selection_len(e) }, 1,
                   "and it reports what the gesture actually did");
        unsafe { jas_engine_free(e) };
    }

    /// ⛔ BL5: NO STRING CROSSES. The tool list is read back by INDEX, as
    /// static bytes the shell copies -- the same shape `jas_corpus_name` uses,
    /// and the reason neither needs `jas_free`.
    #[test]
    fn the_tool_list_crosses_as_indices_and_static_bytes() {
        assert_eq!(unsafe { jas_tool_count() }, TOOL_IDS.len());
        let mut len = 0usize;
        let p = unsafe { jas_tool_name(0, &mut len) };
        assert!(!p.is_null());
        let name = std::str::from_utf8(unsafe { std::slice::from_raw_parts(p, len) }).unwrap();
        assert_eq!(name, "selection");

        let mut n = 0usize;
        assert!(unsafe { jas_tool_name(TOOL_IDS.len(), &mut n) }.is_null(),
                "an out-of-range index returns NULL, not a wild pointer");
        assert_eq!(n, 0, "and writes a zero length beside it");
    }

    /// Row 528: `jas_canvas_cursor` is fail-closed on NULL and tracks the
    /// active tool's dynamic state (Hand panning, Zoom Alt, Artboard hover and
    /// drag handles/interior/empty, Type, Blob Brush).
    #[test]
    fn row528_jas_canvas_cursor_tracks_tool_and_pointer_state() {
        let _counters = crate::ffi_instr::test_lock::lock();
        let read_cursor = |e: *mut JasEngine| -> Option<String> {
            let mut len = usize::MAX;
            let p = unsafe { jas_canvas_cursor(e, &mut len) };
            if p.is_null() {
                assert_eq!(len, 0, "NULL cursor must pair with zero length");
                return None;
            }
            let bytes = unsafe { std::slice::from_raw_parts(p, len) };
            Some(std::str::from_utf8(bytes).expect("UTF-8 cursor token").to_string())
        };

        assert_eq!(read_cursor(std::ptr::null_mut()), None, "NULL engine is fail-closed");

        let e = jas_engine_new();
        // Before any tool is selected, defaults to selection -> "arrow".
        assert_eq!(read_cursor(e).as_deref(), Some("arrow"));

        // Hand: idle -> open_hand, press -> grabbing, release -> open_hand.
        let hand_idx = selectable_index("hand").expect("hand tool");
        assert_eq!(unsafe { jas_set_tool(e, hand_idx) }, JasStatus::Ok);
        assert_eq!(read_cursor(e).as_deref(), Some("open_hand"));
        unsafe { jas_pointer_event(e, KIND_PRESS, 50.0, 50.0, 0) };
        assert_eq!(read_cursor(e).as_deref(), Some("grabbing"));
        unsafe { jas_pointer_event(e, KIND_RELEASE, 80.0, 60.0, 0) };
        assert_eq!(read_cursor(e).as_deref(), Some("open_hand"));

        // Zoom: idle -> zoom_in, alt move -> zoom-out, plain move -> zoom_in.
        let zoom_idx = selectable_index("zoom").expect("zoom tool");
        assert_eq!(unsafe { jas_set_tool(e, zoom_idx) }, JasStatus::Ok);
        assert_eq!(read_cursor(e).as_deref(), Some("zoom_in"));
        unsafe { jas_pointer_event(e, KIND_MOVE, 40.0, 40.0, MOD_ALT) };
        assert_eq!(read_cursor(e).as_deref(), Some("zoom-out"));
        unsafe { jas_pointer_event(e, KIND_MOVE, 45.0, 45.0, 0) };
        assert_eq!(read_cursor(e).as_deref(), Some("zoom_in"));

        // Artboard: seed a single 200x200 artboard at (0, 0) and select it in
        // the Artboards panel so its 8 resize handles are active.
        let engine_ref = unsafe { &*e };
        let mut ab = crate::document::artboard::Artboard::default_with_id("A".into());
        ab.name = "Artboard 1".into();
        ab.x = 0.0;
        ab.y = 0.0;
        ab.width = 200.0;
        ab.height = 200.0;
        engine_ref.with_model_mut(|m| {
            let mut doc = m.document().clone();
            doc.artboards = vec![ab.clone()];
            m.with_txn(|m| m.set_document(doc));
            m.zoom_level = 1.0;
            m.view_offset_x = 0.0;
            m.view_offset_y = 0.0;
        });
        let ab_idx = selectable_index("artboard").expect("artboard tool");
        assert_eq!(unsafe { jas_set_tool(e, ab_idx) }, JasStatus::Ok);
        assert_eq!(read_cursor(e).as_deref(), Some("crosshair"));

        // Click inside artboard A to select it (real user path through FFI).
        unsafe {
            jas_pointer_event(e, KIND_PRESS, 100.0, 100.0, 0);
            jas_pointer_event(e, KIND_RELEASE, 100.0, 100.0, 0);
        }

        // Hover empty, interior, alt+interior, and all four resize axes.
        unsafe { jas_pointer_event(e, KIND_MOVE, 350.0, 350.0, 0) };
        assert_eq!(read_cursor(e).as_deref(), Some("crosshair"));
        unsafe { jas_pointer_event(e, KIND_MOVE, 100.0, 100.0, 0) };
        assert_eq!(read_cursor(e).as_deref(), Some("move"));
        unsafe { jas_pointer_event(e, KIND_MOVE, 100.0, 100.0, MOD_ALT) };
        assert_eq!(read_cursor(e).as_deref(), Some("copy"));
        unsafe { jas_pointer_event(e, KIND_MOVE, 0.0, 0.0, 0) };
        assert_eq!(read_cursor(e).as_deref(), Some("nwse-resize"));
        unsafe { jas_pointer_event(e, KIND_MOVE, 200.0, 0.0, 0) };
        assert_eq!(read_cursor(e).as_deref(), Some("nesw-resize"));
        unsafe { jas_pointer_event(e, KIND_MOVE, 100.0, 0.0, 0) };
        assert_eq!(read_cursor(e).as_deref(), Some("ns-resize"));
        unsafe { jas_pointer_event(e, KIND_MOVE, 200.0, 100.0, 0) };
        assert_eq!(read_cursor(e).as_deref(), Some("ew-resize"));

        // Alt-press on interior enters duplicating_pending -> "copy".
        unsafe { jas_pointer_event(e, KIND_PRESS, 100.0, 100.0, MOD_ALT) };
        assert_eq!(read_cursor(e).as_deref(), Some("copy"));
        unsafe { jas_pointer_event(e, KIND_RELEASE, 100.0, 100.0, MOD_ALT) };

        // Native type tool -> "text"; blob_brush -> "none".
        let type_idx = selectable_index("type").expect("type tool");
        assert_eq!(unsafe { jas_set_tool(e, type_idx) }, JasStatus::Ok);
        assert_eq!(read_cursor(e).as_deref(), Some("text"));

        let blob_idx = selectable_index("blob_brush").expect("blob_brush tool");
        assert_eq!(unsafe { jas_set_tool(e, blob_idx) }, JasStatus::Ok);
        assert_eq!(read_cursor(e).as_deref(), Some("none"));

        unsafe { jas_engine_free(e) };
    }

    /// TYPING.md, *A new text*: in the font, style and size of the Character panel.
    #[test]
    fn a_new_text_has_the_font_of_the_character_panel() {
        let _counters = crate::ffi_instr::test_lock::lock();
        use crate::geometry::element::Element;
        use crate::interpreter::character_host::CHARACTER_PANEL;
        let e = jas_engine_new();
        let engine = unsafe { e.as_ref() }.unwrap();
        engine.with_store_mut(|s| {
            if s.panel_scope(CHARACTER_PANEL).is_none() { s.init_panel(CHARACTER_PANEL, Default::default()); }
            s.set_panel(CHARACTER_PANEL, "font_family", "Georgia".into());
            s.set_panel(CHARACTER_PANEL, "style_name", "Bold".into());
            s.set_panel(CHARACTER_PANEL, "font_size", 30.0.into());
        });
        assert_eq!(unsafe { jas_set_tool(e, selectable_index("type").unwrap()) }, JasStatus::Ok);
        for kind in [KIND_PRESS, KIND_RELEASE] { unsafe { jas_pointer_event(e, kind, 200.0, 200.0, 0) }; }
        engine.with_model(|m| {
            let doc = m.document();
            let Some(Element::Text(t)) = doc.get_element(&doc.selection[0].path) else { panic!("no text") };
            assert_eq!((t.font_family.as_str(), t.font_size, t.font_weight.as_str()), ("Georgia", 30.0, "bold"));
        });
        unsafe { jas_engine_free(e) };
    }
}
