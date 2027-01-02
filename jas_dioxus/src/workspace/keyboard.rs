//! Keyboard event handlers extracted from `app.rs`.
//!
//! Provides `make_keydown_handler` and `make_keyup_handler` which return
//! closures suitable for `onkeydown` / `onkeyup` in the main `App` component.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;

use super::app_state::AppState;
use super::clipboard::{
    clipboard_read_and_paste, clipboard_write, save_active_document, open_file_dialog, selection_to_svg,
};

/// Check if the keyboard event originated from a text input element.
/// When true, non-modifier keys (Backspace, Delete, letters) should
/// be left to the input — not intercepted as app shortcuts.
fn event_targets_input(evt: &Event<KeyboardData>) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let Some(el) = doc.active_element() {
                let tag = el.tag_name().to_uppercase();
                return matches!(tag.as_str(), "INPUT" | "TEXTAREA" | "SELECT");
            }
        }
    }
    false
}

/// Whether an element holds text that a person edits, by its tag and its
/// `type`. A checkbox, a slider and a menu take the focus too, and an undo
/// typed there is the drawing's.
fn holds_text(tag: &str, input_type: &str) -> bool {
    match tag {
        "TEXTAREA" => true,
        "INPUT" => !matches!(
            input_type,
            "checkbox" | "radio" | "range" | "color" | "button" | "submit" | "reset" | "file" | "image"
        ),
        _ => false,
    }
}

/// Whether a Cmd/Ctrl chord edits the text of the box that has the focus:
/// select all, copy, cut, paste, undo and redo, and the keys that move or
/// delete by a word or a line. Every other chord (Save, Open, Group) stays the
/// app's, and so does Shift+Cmd+A, which deselects the drawing.
fn chord_edits_text(key: &Key, shift: bool, alt: bool) -> bool {
    match key {
        Key::Character(c) if !alt => match c.to_ascii_lowercase().as_str() {
            "a" | "c" | "x" => !shift,
            "v" | "z" => true,
            _ => false,
        },
        Key::Backspace | Key::Delete | Key::Home | Key::End
        | Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => true,
        _ => false,
    }
}

/// Whether the focused element holds text ([`holds_text`]).
fn focus_holds_text() -> bool {
    #[cfg(target_arch = "wasm32")]
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element()) {
        let kind = el.get_attribute("type").unwrap_or_default().to_ascii_lowercase();
        return holds_text(&el.tag_name().to_uppercase(), &kind);
    }
    false
}

/// Enter in a panel's box of one line: the word is entered as leaving the box
/// enters it, and the keys are the drawing's again (`KEYBOARD_HOME_JS`). Kept, the
/// next tool's letter went into the box and the words after it became commands.
fn leave_the_box() {
    #[cfg(target_arch = "wasm32")]
    if let Some(el) = focused_element() {
        let kind = el.get_attribute("type").unwrap_or_default().to_ascii_lowercase();
        if enter_leaves(&el.tag_name().to_uppercase(), &kind) {
            let _ = el.blur();
        }
    }
}

/// Whether Enter ends the typing in an element: in a box of one line that holds
/// text. In one of several lines it is a line break, a list opens, and a slider
/// or a checkbox has no typing to end.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn enter_leaves(tag: &str, input_type: &str) -> bool {
    tag == "INPUT" && holds_text(tag, input_type)
}

/// The DOM id of the root wrapper div that carries `onkeydown` / `onkeyup`
/// (see `app.rs`). It is the app's primary keyboard surface: it holds
/// `tabindex="0"`, and clicking the canvas — or any non-focusable chrome —
/// moves focus here, because the browser focuses the nearest focusable
/// ancestor.
pub(crate) const APP_ROOT_ID: &str = "jas-app-root";

/// The DOM id of the drawing canvas (see `app.rs`). It carries no `tabindex`
/// today, so it cannot itself be the active element; it is named here so the
/// app's keyboard surfaces are stated by INTENT rather than left to depend on
/// that fact staying true.
pub(crate) const CANVAS_ID: &str = "jas-canvas";

/// Pure half of [`focus_on_app_surface`]: given the focused element's tag name
/// and id, is that one of the app's OWN keyboard surfaces — an element with no
/// native action of its own for the keys this handler claims?
///
/// An ALLOWLIST of two named surfaces, deliberately, rather than a blocklist of
/// the elements that DO own a key: a blocklist has to enumerate `<button>`,
/// `<a href>`, `<summary>`, `contenteditable`, `<input>`/`<textarea>`/`<select>`
/// … and silently steals the key from whatever it forgets. The allowlist can
/// only ever be too conservative, which costs a browser default the app did not
/// need — never a widget's own behavior.
// The wasm focus read below is the only production caller and it is compiled
// out on the host, so a host build sees this as dead outside its tests.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn is_app_key_surface(tag: &str, id: &str) -> bool {
    if id == APP_ROOT_ID || id == CANVAS_ID {
        return true;
    }
    // Nothing focused: focus sits at the document default, where no element
    // owns a default action, so there is none to take away.
    matches!(tag.to_ascii_uppercase().as_str(), "BODY" | "HTML")
}

/// Does focus rest on one of the app's own keyboard surfaces?
///
/// The guard on suppressing a key's browser default: the default action of a
/// key belongs to whatever element has focus, so the app may claim it only
/// where the focused element has no default action of its own. See
/// [`is_app_key_surface`] for why this is an allowlist.
fn focus_on_app_surface() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            return match doc.active_element() {
                Some(el) => is_app_key_surface(&el.tag_name(), &el.id()),
                // No active element at all — as with body focus, nothing owns
                // the key.
                None => true,
            };
        }
    }
    // Native builds have no browser default action to suppress.
    false
}

/// Do the arrow keys belong to the canvas? On the web, only while focus rests
/// on the app's own surface ([`focus_on_app_surface`]): a focused panel
/// control keeps its own arrows. A native build has no focused DOM control.
fn arrows_reach_the_canvas() -> bool {
    cfg!(not(target_arch = "wasm32")) || focus_on_app_surface()
}

/// Whether an element has a use of its own for Enter: a button or a link is
/// pressed by it, a menu opens, a text box of several lines takes a new line.
fn takes_enter(tag: &str, role: &str) -> bool {
    matches!(tag, "BUTTON" | "A" | "SELECT" | "TEXTAREA") || role == "button"
}

/// The focused element, when it is an HTML one.
#[cfg(target_arch = "wasm32")]
fn focused_element() -> Option<web_sys::HtmlElement> {
    use wasm_bindgen::JsCast;
    web_sys::window()?.document()?.active_element()?.dyn_into().ok()
}

/// Whether the focused element [`takes_enter`].
fn focus_takes_enter() -> bool {
    #[cfg(target_arch = "wasm32")]
    if let Some(el) = focused_element() {
        return takes_enter(&el.tag_name().to_uppercase(), &el.get_attribute("role").unwrap_or_default());
    }
    false
}

/// What the open dialog answers a key ([`resolve_key::dialog_key`]), in the
/// scope its body is drawn with.
///
/// [`resolve_key::dialog_key`]: crate::workspace::resolve_key::dialog_key
fn dialog_answer(
    st: &AppState,
    ds: &crate::interpreter::dialog_view::DialogState,
    chord: &crate::workspace::resolve_key::KeyChord,
    repeat: bool,
    the_controls: bool,
) -> crate::workspace::resolve_key::DialogKey {
    use crate::interpreter::{dialog_state::body_scope_for, renderer::build_dialog_outer_scope, workspace::Workspace};
    let Some(ws) = Workspace::load() else { return crate::workspace::resolve_key::DialogKey::Nothing };
    let Some(spec) = ws.dialog(&ds.id) else { return crate::workspace::resolve_key::DialogKey::Nothing };
    let live = crate::workspace::dock_panel::build_live_state_map(st);
    let scope = body_scope_for(ds, &live, &build_dialog_outer_scope(st), Some(&st.workspace_layout.appearance));
    crate::workspace::resolve_key::dialog_key(spec, chord, repeat, the_controls, &scope)
}

/// A key with a dialog open (SCHEMA.md, "Keys While a Dialog Is Open"): nothing
/// behind the dialog is told of it.
fn dialog_takes_key(
    evt: &Event<KeyboardData>,
    app: &Rc<RefCell<AppState>>,
    dialog_sig: Signal<Option<crate::interpreter::dialog_view::DialogState>>,
) {
    use crate::workspace::resolve_key::{asks_for_the_default, resolve_key, DialogKey, KeyChord};
    let data = evt.data();
    // An input method's key composes a letter; it is no key press yet.
    if data.is_composing() {
        return;
    }
    let (key, mods, repeat) = (data.key(), data.modifiers(), data.is_auto_repeating());
    let cmd = mods.meta() || mods.ctrl();
    let chord = KeyChord::new(&key.to_string(), cmd, mods.shift(), mods.alt(), false);
    // A chord the app binds must not become the browser's (its Save, its Zoom).
    // One that edits the word being typed is the text box's (row 694).
    let is_the_boxes = chord_edits_text(&key, mods.shift(), mods.alt()) && focus_holds_text();
    if cmd && !is_the_boxes && resolve_key(&chord).is_some() {
        evt.prevent_default();
    }
    if asks_for_the_default(&chord, repeat, focus_takes_enter()) {
        evt.prevent_default();
        press_the_default(app.clone(), dialog_sig, chord);
        return;
    }
    let Some(ds) = dialog_sig.peek().clone() else { return };
    // Tab stays in the dialog (row 738).
    #[cfg(target_arch = "wasm32")]
    if key == Key::Tab && !cmd && !mods.alt() {
        use wasm_bindgen::JsCast;
        let dom_id = crate::workspace::test_hook::dialog_dom_id(&ds.id);
        let dialog = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(&dom_id));
        if let Some(dialog) = dialog.and_then(|d| d.dyn_into::<web_sys::HtmlElement>().ok())
            && tab_goes_round(&dialog, mods.shift())
        {
            evt.prevent_default();
        }
        return;
    }
    if dialog_answer(&app.borrow(), &ds, &chord, repeat, false) == DialogKey::Dismiss {
        evt.prevent_default();
        let mut sig = dialog_sig;
        crate::interpreter::dialog_view::close_dialog(&mut sig);
    }
}

/// Tab in the open dialog (Shift+Tab when `back`), where the browser's own step
/// would leave it: past the last control comes the first, and before the first
/// the last. False where the browser's step stays inside, and then nothing is
/// done here: the order between the controls is the browser's.
#[cfg(target_arch = "wasm32")]
fn tab_goes_round(dialog: &web_sys::HtmlElement, back: bool) -> bool {
    use wasm_bindgen::JsCast;
    use web_sys::{HtmlElement, HtmlInputElement};
    let Some(win) = web_sys::window() else { return false };
    let Ok(found) = dialog.query_selector_all("a[href],button,input,select,textarea,[tabindex]") else { return false };
    let seen = |el: &HtmlElement| {
        let hidden = win.get_computed_style(el).ok().flatten()
            .is_some_and(|css| css.get_property_value("visibility").is_ok_and(|v| v != "visible"));
        !hidden && (el.offset_width() > 0 || el.offset_height() > 0)
    };
    let stops: Vec<HtmlElement> = (0..found.length())
        .filter_map(|i| found.item(i)?.dyn_into::<HtmlElement>().ok())
        .filter(|el| el.tab_index() >= 0 && !el.matches(":disabled").unwrap_or(false) && seen(el))
        .collect();
    // The radio buttons of one name are one stop: the checked one, if any is.
    let radio = |el: &HtmlElement| el.dyn_ref::<HtmlInputElement>().filter(|i| i.type_() == "radio").cloned();
    let group = |el: &HtmlElement| radio(el).map(|i| i.name()).filter(|name| !name.is_empty());
    let one_stop = |a: &HtmlElement, b: &HtmlElement| a == b || (group(a).is_some() && group(a) == group(b));
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return dialog.focus().is_ok();
    };
    let (edge, to) = if back { (first, last) } else { (last, first) };
    let on_the_way = |at: &HtmlElement| at != dialog && dialog.contains(Some(at)) && !one_stop(at, edge);
    if focused_element().is_some_and(|at| on_the_way(&at)) {
        return false;
    }
    let to = stops.iter().find(|s| one_stop(s, to) && radio(s).is_some_and(|i| i.checked())).unwrap_or(to);
    // A Tab of the browser's own selects the word in the box it comes to.
    if let Some(input) = to.dyn_ref::<HtmlInputElement>() {
        input.select();
    }
    to.focus().is_ok()
}

/// Enter in a dialog: the word being typed is entered, as leaving its box
/// enters it; the dialog is drawn again; and then its default button is pressed
/// if it is enabled NOW, through its own click, the door a pointer's press
/// takes. A button that is not pressed gives the box its focus back.
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
fn press_the_default(
    app: Rc<RefCell<AppState>>,
    dialog_sig: Signal<Option<crate::interpreter::dialog_view::DialogState>>,
    chord: crate::workspace::resolve_key::KeyChord,
) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::{prelude::*, JsCast};
        let typing = focused_element().filter(|_| focus_holds_text());
        let asked = dialog_sig.peek().as_ref().map(|ds| ds.id.clone());
        if let Some(el) = &typing {
            let _ = el.blur();
        }
        let typed_in = typing.map(|el| el.id());
        let then = Closure::once(Box::new(move || {
            // The dialog the key was pressed in, or none: never the next one.
            let Some(ds) = dialog_sig.peek().clone().filter(|ds| Some(&ds.id) == asked.as_ref()) else { return };
            let answer = dialog_answer(&app.borrow(), &ds, &chord, false, false);
            let element = |id: &str| web_sys::window()?.document()?.get_element_by_id(id)?
                .dyn_into::<web_sys::HtmlElement>().ok();
            if let crate::workspace::resolve_key::DialogKey::Press(id) = answer {
                if let Some(button) = element(&id) { button.click(); }
            } else if let Some(el) = typed_in.as_deref().and_then(element) {
                let _ = el.focus();
            }
        }) as Box<dyn FnOnce()>);
        if let Some(win) = web_sys::window() {
            let _ = win.request_animation_frame(then.as_ref().unchecked_ref());
        }
        then.forget();
    }
}

/// Who answers a key while a text is typed on the canvas (TYPING.md, the table
/// of keys).
#[derive(Debug, PartialEq, Eq)]
enum TypingTakes {
    /// The typing session: letters, arrows, its own copy, undo and so on.
    Session,
    /// The clipboard, whose text comes later.
    Paste,
    /// Save, and the typing goes on.
    Save,
}

fn typing_takes(key: &Key, cmd: bool) -> TypingTakes {
    match key {
        Key::Character(c) if cmd && c.eq_ignore_ascii_case("v") => TypingTakes::Paste,
        Key::Character(c) if cmd && c.eq_ignore_ascii_case("s") => TypingTakes::Save,
        _ => TypingTakes::Session,
    }
}

/// The action of a command chord that opens a dialog and that no arm of the
/// handler answers itself: Ctrl+P and Ctrl+Q, as the shared table binds them.
fn dialog_chord(c: &str, shift: bool, alt: bool) -> Option<&'static str> {
    let chord = crate::workspace::resolve_key::KeyChord::new(c, true, shift, alt, false);
    let action = crate::workspace::resolve_key::resolve_key(&chord)?.action;
    ["open_print_dialog", "quit"].into_iter().find(|a| *a == action)
}

/// A key that the tool in use claims (`claims_keys`) goes to its `on_keydown`.
/// The tool runs on its own store, so it is handed the Artboards panel's
/// selection; a dialog it opens (an orphaning delete) moves to the app's dialog
/// signal, as a pointer event's does.
fn give_claimed_key(
    act: &Rc<RefCell<dyn FnMut(Box<dyn FnOnce(&mut AppState)>)>>,
    mut dialog_sig: Signal<Option<crate::interpreter::dialog_view::DialogState>>,
    name: &'static str,
    mods: &Modifiers,
) {
    let km = crate::tools::tool::KeyMods {
        shift: mods.shift(), ctrl: mods.ctrl(), alt: mods.alt(), meta: mods.meta(),
    };
    (act.borrow_mut())(Box::new(move |st: &mut AppState| {
        let kind = st.active_tool;
        let app_state = crate::workspace::dock_panel::build_tool_state_map(st);
        let facts = st.artboard_tool_facts();
        let opened = if let Some(tab) = st.tab_mut()
            && let Some(tool) = tab.tools.get_mut(&kind) {
                tool.sync_global_state(&app_state);
                tool.set_document_facts(&facts);
                tool.on_key_event(&mut tab.model, name, km);
                tool.take_opened_dialog()
            } else {
                None
            };
        if let Some((id, params)) = opened {
            let live_state = crate::workspace::dock_panel::build_live_state_map(st);
            crate::interpreter::dialog_view::open_dialog(&mut dialog_sig, &id, &params, &live_state);
        }
    }));
}

/// Build the `onkeydown` closure for the main application.
pub(crate) fn make_keydown_handler(
    act: Rc<RefCell<dyn FnMut(Box<dyn FnOnce(&mut AppState)>)>>,
    app: Rc<RefCell<AppState>>,
    revision: Signal<u64>,
    dialog_sig: Signal<Option<crate::interpreter::dialog_view::DialogState>>,
) -> impl FnMut(Event<KeyboardData>) {
    let app_for_keys = app;
    let revision_for_keys = revision;
    move |evt: Event<KeyboardData>| {
        let key = evt.data().key();
        let mods = evt.data().modifiers();
        let cmd = mods.meta() || mods.ctrl();

        // With a dialog open the keyboard is the dialog's (row 733).
        if dialog_sig.peek().is_some() {
            dialog_takes_key(&evt, &app_for_keys, dialog_sig);
            return;
        }

        // If a text input / textarea / select has DOM focus, let it
        // handle non-modifier keys before any in-canvas tool session
        // claims them. Otherwise clicking a panel field while a Type
        // Tool session is open would route the keystroke into the
        // canvas instead of the panel input. A Cmd/Ctrl chord that edits
        // text is the text box's as well: Cmd+X in a hex box cuts the word
        // and not the drawing (row 694). The other chords pass through.
        let is_the_boxes = !cmd
            || (chord_edits_text(&key, mods.shift(), mods.alt()) && focus_holds_text());
        if event_targets_input(&evt) && is_the_boxes {
            // The Enter that ends an input method's word is not the box's.
            if key == Key::Enter && !evt.data().is_composing() {
                leave_the_box();
            }
            return;
        }

        // Enter and Escape are keys this app acts on: below, both commit or
        // cancel the active tool's session, and Escape steps out of mask
        // isolation / mask editing. The other keys this handler claims also
        // suppress the browser's default action — the Cmd chords, every key
        // the text-session path just below consumes (Tab is the browser's,
        // row 370) —
        // while these two did not. Suppress it here too, so a key the app
        // handles is consistently a key the browser does not also act on.
        //
        // BUT ONLY ON THE APP'S OWN KEYBOARD SURFACE, and that gate is the
        // load-bearing part. The default action of a key belongs to whatever
        // element has focus, so the app may claim it only where the focused
        // element has no default action of its own. Both halves of that law
        // were MEASURED on this app, not assumed:
        //
        //   * a focused <button> — a dialog's OK, a dialog's close X, a
        //     pane Restore button (app.rs) — is activated by Enter NATIVELY.
        //     (Document tabs are non-focusable divs, so they are not in this
        //     set.) Suppressing
        //     the default while one has focus fires no click at all: File ▸
        //     Document Setup with OK focused reported defaultPrevented=true,
        //     zero click events, and the dialog would not close from the
        //     keyboard. (`scripts/gui_checks.py::button_enter_activates` pins
        //     exactly this, and `--regress enter_default_stolen` re-injects the
        //     over-broad claim.)
        //   * a focused field commits through its `change` event, and in Chrome
        //     that event is part of the DEFAULT ACTION of the Enter keypress:
        //     with the default prevented, a length input keeps the raw text "3"
        //     and no `change` ever fires, where an untouched Enter commits and
        //     the field redisplays "3 pt".
        //
        // The gate covers both, and covers the Cmd/Ctrl+Enter field chords that
        // KEYBOARD_SHORTCUTS.md §Transform panel specifies (Shift/Alt/Ctrl +
        // Enter apply a value with the field focused) — those skip the
        // input-focus return above, because it exempts `!cmd` only, and reach
        // here with a field focused, where the gate declines.
        if matches!(key, Key::Enter | Key::Escape) && focus_on_app_surface() {
            evt.prevent_default();
        }

        // Whether the active tool is in a text-editing session (read here,
        // before the Escape order below asks it).
        let tool_captures = {
            let st = app_for_keys.borrow();
            st.tab().and_then(|tab| {
                tab.tools.get(&st.active_tool).map(|t| t.captures_keyboard())
            }).unwrap_or(false)
        };

        // The Gradient eyedropper's armed pick takes an Escape FIRST and
        // nothing else sees it (row 198; the engine's key door and the Mac
        // do the same), by [`escape_taker`]'s order (row 201). Not gated on
        // the app surface: right after the click that armed it, focus is on
        // the eyedropper button itself.
        if matches!(key, Key::Escape)
            && escape_taker(app_for_keys.borrow().gradient_panel.picking, tool_captures) == EscapeTaker::Pick
        {
            evt.prevent_default();
            (act.borrow_mut())(Box::new(|st: &mut AppState| {
                st.try_cancel_gradient_pick();
            }));
            return;
        }

        // If the active tool is in a text-editing session, route the
        // event there first. The tool's `on_key_event` consumes printable
        // characters, navigation, deletion, and the in-session shortcuts
        // (Cmd+A/C/X/Z). Cmd+V still goes through the async clipboard
        // path below; we then call `paste_text` on the tool.
        if tool_captures {
            // Cmd+V is handled by the async clipboard path so the tool
            // can receive the actual text.
            let takes = typing_takes(&key, cmd);
            if takes == TypingTakes::Save {
                // The save ends the step; the session stays open after it.
                evt.prevent_default();
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    save_active_document(st);
                }));
                return;
            }
            if takes == TypingTakes::Session {
                let key_str: String = match &key {
                    Key::Character(c) => c.clone(),
                    Key::Enter => "Enter".to_string(),
                    Key::Escape => "Escape".to_string(),
                    Key::Backspace => "Backspace".to_string(),
                    Key::Delete => "Delete".to_string(),
                    Key::ArrowLeft => "ArrowLeft".to_string(),
                    Key::ArrowRight => "ArrowRight".to_string(),
                    Key::ArrowUp => "ArrowUp".to_string(),
                    Key::ArrowDown => "ArrowDown".to_string(),
                    Key::Home => "Home".to_string(),
                    Key::End => "End".to_string(),
                    Key::Tab => "Tab".to_string(),
                    _ => String::new(),
                };
                if !key_str.is_empty() {
                    evt.prevent_default();
                    let km = crate::tools::tool::KeyMods {
                        shift: mods.shift(),
                        ctrl: mods.ctrl(),
                        alt: mods.alt(),
                        meta: mods.meta(),
                    };
                    (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                        let kind = st.active_tool;
                        if let Some(tab) = st.tab_mut()
                            && let Some(tool) = tab.tools.get_mut(&kind) {
                                tool.on_key_event(&mut tab.model, &key_str, km);
                            }
                    }));
                    return;
                }
            } else {
                evt.prevent_default();
                // The session is asked first; what it declines (artwork) is the
                // document's, by the same action as when nothing is typed.
                let action = if mods.shift() { "paste_in_place" } else { "paste" };
                clipboard_read_and_paste(app_for_keys.clone(), revision_for_keys, dialog_sig, action);
                return;
            }
        }

        match key {
            // --- Modifier-key tracking for tools ---
            // Modifier keys (Alt, Shift, Ctrl, Meta) by themselves don't
            // dispatch through the standard tool key path, but tools
            // that flip cursor / overlay state on modifier press want
            // to know. Route bare Alt / Shift / Ctrl / Meta down to the
            // active tool's on_keydown handler so YAML can react. The
            // matching keyup case is in `make_keyup_handler`.
            Key::Alt | Key::Shift | Key::Control | Key::Meta => {
                let key_str: String = match &key {
                    Key::Alt     => "Alt".into(),
                    Key::Shift   => "Shift".into(),
                    Key::Control => "Control".into(),
                    Key::Meta    => "Meta".into(),
                    _            => String::new(),
                };
                let km = crate::tools::tool::KeyMods {
                    shift: mods.shift(),
                    ctrl: mods.ctrl(),
                    alt: mods.alt(),
                    meta: mods.meta(),
                };
                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                    let kind = st.active_tool;
                    if let Some(tab) = st.tab_mut()
                        && let Some(tool) = tab.tools.get_mut(&kind) {
                            tool.on_key_event(&mut tab.model, &key_str, km);
                        }
                    crate::workspace::app::modifiers_in_tool(st, km.shift || key_str == "Shift", km.alt || key_str == "Alt");
                }));
            }
            // Tab is the browser's: it walks focus (row 370). An arm here
            // used to keep a Tab and cycle `focused_panel` while focus was on
            // BODY or HTML, but this handler is on the app root, which a
            // body-focused keydown never passes through, so it never fired;
            // and `focused_panel` is drawn by no view. GUIEYES
            // `cold_start_tab` reads both cold starts walking.
            // --- Modifier shortcuts ---
            Key::Character(ref c) if (c == "z" || c == "Z") && cmd => {
                evt.prevent_default();
                // The action's YAML (`doc.op: {op: undo|redo}`), as the menu
                // runs it (STATUS-jas item 36).
                let action: &'static str = if mods.shift() { "redo" } else { "undo" };
                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                    if let Some(tab) = st.tab() {
                        // Recorder: history nav segments an open
                        // gesture case (pre-nav doc is the oracle).
                        crate::recorder::hooks::history_nav(&tab.model);
                    }
                    let _ = crate::interpreter::renderer::dispatch_action(
                        action, &serde_json::Map::new(), st);
                }));
            }
            Key::Character(ref c) if (c == "c" || c == "C") && cmd => {
                evt.prevent_default();
                // As the menu runs it: the action's YAML
                // (`doc.copy_selection_to_clipboard`) writes the selection's
                // payload to the SYSTEM clipboard, the only clipboard (D4/D5).
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    let _ = crate::interpreter::renderer::dispatch_action(
                        "copy", &serde_json::Map::new(), st);
                }));
            }
            Key::Character(ref c) if (c == "x" || c == "X") && cmd => {
                evt.prevent_default();
                // Reference-aware cut (warn-then-orphan). Cut is
                // copy-to-clipboard + delete, so it can orphan live
                // instances exactly like delete; gate it identically to the
                // Delete/Backspace handler. Empty -> cut inline exactly as
                // before (copy + snapshot + delete, no dialog). Non-empty ->
                // open the confirm dialog with the orphan count and return
                // WITHOUT mutating the clipboard or document; the dialog's
                // Cut button runs copy + snapshot + delete_selection, so
                // Cancel is a true no-op. Selection is left intact so the OK
                // action cuts the same elements.
                let orphan_count: usize = {
                    let st = app_for_keys.borrow();
                    match st.tab() {
                        Some(tab) => {
                            let doc = tab.model.document();
                            let paths: Vec<Vec<usize>> = doc
                                .selection
                                .iter()
                                .map(|es| es.path.clone())
                                .collect();
                            crate::document::dependency_index::orphaned_references(
                                doc, &paths,
                            )
                            .len()
                        }
                        None => 0,
                    }
                };
                if orphan_count == 0 {
                    (act.borrow_mut())(Box::new(|st: &mut AppState| {
                        if st.tab().is_none() { return; }
                        // Copy to the SYSTEM clipboard (the only clipboard —
                        // D4/D5, see `TabState`), then delete.
                        if let Some(svg) = selection_to_svg(st) {
                            clipboard_write(svg);
                        }
                        let Some(tab) = st.tab_mut() else { return; };
                        crate::document::op_apply::journal_delete_selection(
                            &mut tab.model, "cut_selection");
                    }));
                } else {
                    let live_state = {
                        let st = app_for_keys.borrow();
                        crate::workspace::dock_panel::build_live_state_map(&st)
                    };
                    let mut params = serde_json::Map::new();
                    params.insert("count".to_string(), serde_json::json!(orphan_count));
                    let mut sig = dialog_sig;
                    crate::interpreter::dialog_view::open_dialog(
                        &mut sig,
                        "cut_orphan_confirm",
                        &params,
                        &live_state,
                    );
                }
            }
            Key::Character(ref c) if (c == "v" || c == "V") && cmd => {
                evt.prevent_default();
                // Ctrl+Shift+V is Paste in Place; each runs its action's YAML,
                // which holds the offset, as the engine's key route does.
                // R2: the keyboard paste is always the FLATTENING one. R3 is
                // menu-only by design (see workspace/shortcuts.yaml).
                let action = if mods.shift() { "paste_in_place" } else { "paste" };
                clipboard_read_and_paste(app_for_keys.clone(), revision_for_keys, dialog_sig, action);
            }
            Key::Character(ref c) if (c == "a" || c == "A") && cmd => {
                evt.prevent_default();
                // As the menu runs it (its YAML), never a direct call.
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    super::menu_bar::run_model_verb("select_all", st);
                }));
            }
            Key::Character(ref c) if (c == "2") && cmd => {
                evt.prevent_default();
                if mods.alt() {
                    (act.borrow_mut())(Box::new(|st: &mut AppState| {
                        super::menu_bar::run_model_verb("unlock_all", st);
                    }));
                } else {
                    (act.borrow_mut())(Box::new(|st: &mut AppState| {
                        super::menu_bar::run_model_verb("lock", st);
                    }));
                }
            }
            Key::Character(ref c) if (c == "3") && cmd => {
                evt.prevent_default();
                if mods.alt() {
                    (act.borrow_mut())(Box::new(|st: &mut AppState| {
                        super::menu_bar::run_model_verb("show_all", st);
                    }));
                } else {
                    (act.borrow_mut())(Box::new(|st: &mut AppState| {
                        super::menu_bar::run_model_verb("hide", st);
                    }));
                }
            }
            Key::Character(ref c) if (c == "s" || c == "S") && cmd => {
                evt.prevent_default();
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    save_active_document(st);
                }));
            }
            Key::Character(ref c) if (c == "o" || c == "O") && cmd => {
                evt.prevent_default();
                open_file_dialog(app_for_keys.clone(), revision_for_keys, dialog_sig);
            }
            Key::Character(ref c) if (c == "n" || c == "N") && cmd => {
                evt.prevent_default();
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    st.add_tab(super::app_state::TabState::new());
                }));
            }
            Key::Character(ref c) if (c == "w" || c == "W") && cmd => {
                evt.prevent_default();
                // Through the YAML `close_tab`, so an edited tab asks to save.
                let deferred = Rc::new(RefCell::new(Vec::new()));
                let out = deferred.clone();
                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                    let idx = st.active_tab;
                    *out.borrow_mut() = crate::interpreter::renderer::request_close_tab(st, idx);
                }));
                let mut sig = dialog_sig;
                let effects = deferred.borrow().clone();
                crate::interpreter::renderer::apply_deferred_dialog_effects(
                    &effects, &app_for_keys, &mut sig);
            }
            Key::Character(ref c) if (c == "g" || c == "G") && cmd => {
                evt.prevent_default();
                if mods.shift() {
                    (act.borrow_mut())(Box::new(|st: &mut AppState| {
                        super::menu_bar::run_model_verb("ungroup", st);
                    }));
                } else {
                    (act.borrow_mut())(Box::new(|st: &mut AppState| {
                        super::menu_bar::run_model_verb("group", st);
                    }));
                }
            }
            // Print and Quit, kept from the browser.
            Key::Character(ref c) if cmd && dialog_chord(c, mods.shift(), mods.alt()).is_some() => {
                evt.prevent_default();
                if let Some(action) = dialog_chord(c, mods.shift(), mods.alt()) {
                    crate::interpreter::renderer::dispatch_action_and_show_dialogs(
                        action, &act, &app_for_keys, dialog_sig);
                }
            }
            // --- View shortcuts (Ctrl+=/-, Ctrl+0, Ctrl+Alt+0, Ctrl+1)
            // ---
            // Per ZOOM_TOOL.md §Keyboard shortcuts and actions.
            Key::Character(ref c) if (c == "=" || c == "+") && cmd => {
                evt.prevent_default();
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    let empty = serde_json::Map::new();
                    crate::interpreter::renderer::dispatch_action(
                        "zoom_in", &empty, st,
                    );
                }));
            }
            Key::Character(ref c) if (c == "-" || c == "_") && cmd => {
                evt.prevent_default();
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    let empty = serde_json::Map::new();
                    crate::interpreter::renderer::dispatch_action(
                        "zoom_out", &empty, st,
                    );
                }));
            }
            // Cmd+0 / Cmd+Alt+0 — fit active artboard / fit all
            // artboards. macOS rewrites Option+0 to the degree
            // sign "º", and other layouts produce other characters,
            // so we can't just match on "0". Match by Code instead
            // -- KeyCode 48 is the digit-0 row (always the same
            // physical key regardless of modifiers / layout).
            Key::Character(ref c) if (c == "0" || c == "º") && cmd => {
                evt.prevent_default();
                if mods.alt() {
                    (act.borrow_mut())(Box::new(|st: &mut AppState| {
                        let empty = serde_json::Map::new();
                        crate::interpreter::renderer::dispatch_action(
                            "fit_all_artboards", &empty, st,
                        );
                    }));
                } else {
                    (act.borrow_mut())(Box::new(|st: &mut AppState| {
                        let empty = serde_json::Map::new();
                        crate::interpreter::renderer::dispatch_action(
                            "fit_active_artboard", &empty, st,
                        );
                    }));
                }
            }
            Key::Character(ref c) if c == "1" && cmd => {
                evt.prevent_default();
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    let empty = serde_json::Map::new();
                    crate::interpreter::renderer::dispatch_action(
                        "zoom_to_actual_size", &empty, st,
                    );
                }));
            }
            // --- Tool shortcuts ---
            // The hardcoded per-tool arms were replaced by a single
            // bundle-driven fallback at the end of this match (§5 rec 3):
            // it normalizes the character + modifiers into a KeyChord and
            // resolves it against the shared `shortcuts` table via
            // `resolve_key`. Placing it at the END keeps the special-character
            // arms above (Space, d/x/X) ahead of it. See the `Key::Character
            // (ref c) if !cmd` arm below.
            // --- Spacebar pass-through to Hand (HAND_TOOL.md
            // §Spacebar pass-through) ---
            // Suppressed when a text input has focus (handled
            // earlier in this function via event_targets_input). The
            // matching keyup is in make_keyup_handler; a window that
            // loses the keys first is heard in `App` (its `blur`).
            Key::Character(ref c) if c == " " => {
                (act.borrow_mut())(Box::new(AppState::lend_hand_to_space));
            }
            ref k @ (Key::Escape | Key::Enter) => {
                let escape = *k == Key::Escape;
                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                    escape_or_enter(st, escape);
                }));
            }
            // --- Fill/Stroke shortcuts ---
            Key::Character(ref c) if c == "d" || c == "D" => {
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    st.reset_fill_stroke_defaults();
                }));
            }
            Key::Character(ref c) if c == "x" && !cmd => {
                // Toggle fill/stroke stacking
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    st.toggle_fill_on_top();
                }));
            }
            Key::Character(ref c) if c == "X" && !cmd => {
                // Shift+X: swap fill/stroke colors
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    st.swap_fill_stroke();
                }));
            }
            // --- Nudge (actions.yaml nudge_selection) ---
            // An arrow, or Shift with one, takes the engine's key order
            // (`route_key`): a tool editing text took it above; otherwise the
            // shortcuts.yaml binding is `nudge_selection`, dispatched as the
            // menu would. Only on the app's own surface: a focused panel
            // control (the gradient slider, a button) keeps its arrows. With
            // nothing selected the browser keeps its default too.
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
                if !cmd && arrows_reach_the_canvas() =>
            {
                let name = match key {
                    Key::ArrowLeft => "ArrowLeft",
                    Key::ArrowRight => "ArrowRight",
                    Key::ArrowUp => "ArrowUp",
                    _ => "ArrowDown",
                };
                let km = crate::tools::tool::KeyMods {
                    shift: mods.shift(), ctrl: false, alt: mods.alt(), meta: false,
                };
                let (route, selected) = {
                    let st = app_for_keys.borrow();
                    let tool = st.tab().and_then(|tab| tab.tools.get(&st.active_tool));
                    let route = crate::workspace::resolve_key::route_key(name, km, |k| {
                        tool.is_some_and(|t| t.captures_keyboard() || t.claims_key(k))
                    });
                    (route, st.tab().is_some_and(|tab| !tab.model.document().selection.is_empty()))
                };
                let claimed = {
                    let st = app_for_keys.borrow();
                    st.tab().and_then(|tab| tab.tools.get(&st.active_tool)).is_some_and(|t| t.claims_key(name))
                };
                if claimed {
                    evt.prevent_default();
                    give_claimed_key(&act, dialog_sig, name, &mods);
                } else if let crate::workspace::resolve_key::KeyRoute::Action(cmd) = route
                    && selected
                {
                    evt.prevent_default();
                    (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                        crate::interpreter::renderer::dispatch_action(&cmd.action, &cmd.params, st);
                    }));
                }
            }
            Key::Delete | Key::Backspace => {
                // A tool that CLAIMS the key (`claims_keys`: the Artboard
                // tool's Delete, ARTBOARD_TOOL.md §Delete behavior) takes it,
                // and its handler owns the fall-through to `delete_selection`.
                // It runs on its own store, so it is handed the Artboards
                // panel's selection; a dialog it opens (an orphaning delete)
                // moves to the app's dialog signal, as a pointer event's does.
                let name: &'static str = if matches!(key, Key::Delete) { "Delete" } else { "Backspace" };
                let claimed = {
                    let st = app_for_keys.borrow();
                    st.tab().and_then(|tab| tab.tools.get(&st.active_tool).map(|t| t.claims_key(name)))
                        .unwrap_or(false)
                };
                if claimed {
                    evt.prevent_default();
                    give_claimed_key(&act, dialog_sig, name, &mods);
                    return;
                }
                // Through the YAML `delete_selection`, the reference-aware
                // delete: a delete that would strand a live reference defers
                // `open_dialog: delete_orphan_confirm`, applied once the
                // AppState borrow is released.
                let deferred = Rc::new(RefCell::new(Vec::new()));
                let out = deferred.clone();
                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                    *out.borrow_mut() = crate::interpreter::renderer::dispatch_action(
                        "delete_selection", &serde_json::Map::new(), st);
                }));
                let mut sig = dialog_sig;
                let effects = deferred.borrow().clone();
                crate::interpreter::renderer::apply_deferred_dialog_effects(
                    &effects, &app_for_keys, &mut sig);
            }
            // --- Tool shortcuts (bundle-driven, §5 rec 3) ---
            // Any bare/Shift character key not consumed by a special arm
            // above is normalized into a KeyChord and resolved against the
            // shared bundle `shortcuts` table. The `!cmd` guard leaves
            // Ctrl/Meta menu chords to their own arms; only `select_tool`
            // results are acted on (menu/fill verbs are handled above), and
            // the resolved tool id is dispatched through the same
            // `select_tool` action the toolbar uses — so a single table now
            // drives both the toolbar and the keyboard.
            Key::Character(ref c) if !cmd => {
                let chord = crate::workspace::resolve_key::KeyChord::new(
                    c,
                    false,
                    mods.shift(),
                    mods.alt(),
                    false,
                );
                // Recorder seam hook (dormant unless armed): the KEY
                // seam captures the normalized chord at the resolution
                // point, whatever it resolves to (incl. null).
                crate::recorder::hooks::key_event(&chord);
                if let Some(resolved) = crate::workspace::resolve_key::resolve_key(&chord) {
                    if resolved.action == "select_tool" {
                        let params = resolved.params.clone();
                        let code = evt.data().code().to_string();
                        // A key held down says itself again.
                        if evt.data().is_auto_repeating() { return; }
                        (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                            // Space has lent the Hand: a tool's key does nothing until
                            // it is let go (HAND_TOOL.md, "Edge cases").
                            if st.prior_tool_for_spacebar.is_some() { return; }
                            // A key whose going up was not heard is up.
                            st.give_back_key_tool(None);
                            let prior = st.active_tool;
                            crate::interpreter::renderer::dispatch_action(
                                "select_tool",
                                &params,
                                st,
                            );
                            st.key_took_tool(&code, prior);
                        }));
                    }
                }
            }
            _ => {}
        }
    }
}

/// Build the `onkeyup` closure for the main application.
pub(crate) fn make_keyup_handler(
    act: Rc<RefCell<dyn FnMut(Box<dyn FnOnce(&mut AppState)>)>>,
    app: Rc<RefCell<AppState>>,
) -> impl FnMut(Event<KeyboardData>) {
    move |evt: Event<KeyboardData>| {
        let key = evt.data().key();
        match key {
            Key::Character(ref c) if c == " " => {
                (act.borrow_mut())(Box::new(|st: &mut AppState| {
                    if st.give_back_space_tool() { return; }
                    let kind = st.active_tool;
                    if let Some(tab) = st.tab_mut()
                        && let Some(tool) = tab.tools.get_mut(&kind) {
                            tool.on_key_up(&mut tab.model, " ");
                        }
                }));
            }
            // Mirror the keydown path: route bare modifier-key release
            // to the active tool so cursor / overlay state can clear
            // (e.g. Zoom cursor flips back to "+" on Alt release).
            Key::Alt | Key::Shift | Key::Control | Key::Meta => {
                let key_str: String = match &key {
                    Key::Alt     => "Alt".into(),
                    Key::Shift   => "Shift".into(),
                    Key::Control => "Control".into(),
                    Key::Meta    => "Meta".into(),
                    _            => String::new(),
                };
                let mods = evt.data().modifiers();
                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                    let kind = st.active_tool;
                    if let Some(tab) = st.tab_mut()
                        && let Some(tool) = tab.tools.get_mut(&kind) {
                            tool.on_key_up(&mut tab.model, &key_str);
                        }
                    crate::workspace::app::modifiers_in_tool(st, mods.shift() && key_str != "Shift", mods.alt() && key_str != "Alt");
                }));
            }
            // Whatever the key says now: with Alt it can be another sign or none.
            _ if app.borrow().key_loan.is_some() => {
                let code = evt.data().code().to_string();
                (act.borrow_mut())(Box::new(move |st: &mut AppState| { st.give_back_key_tool(Some(&code)); }));
            }
            _ => {}
        }
    }
}

/// Who takes an Escape, in `keydown`'s order (row 201): the armed eyedropper
/// pick first (row 198), then a tool's text-editing session, then the canvas
/// ([`escape_or_enter`]: the tool, then the mask law). The Mac's `keyDown` and
/// the engine's key door keep the same order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EscapeTaker {
    Pick,
    ToolSession,
    Canvas,
}

pub(crate) fn escape_taker(picking: bool, tool_captures: bool) -> EscapeTaker {
    if picking {
        EscapeTaker::Pick
    } else if tool_captures {
        EscapeTaker::ToolSession
    } else {
        EscapeTaker::Canvas
    }
}

/// Escape or Enter on the canvas: the active tool takes it (as "Escape").
/// Then, on ESCAPE only, the mask law runs (`Model::exit_mask_mode_on_escape`;
/// OPACITY.md §Preview interactions names Escape alone, and the Mac and the
/// engine's key door run it on Escape only; rows 186, 187).
fn escape_or_enter(st: &mut AppState, escape: bool) {
    let kind = st.active_tool;
    if let Some(tab) = st.tab_mut() {
        if let Some(tool) = tab.tools.get_mut(&kind) {
            tool.on_key(&mut tab.model, "Escape");
        }
        if escape {
            tab.model.exit_mask_mode_on_escape();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::html::{HasKeyboardData, input_data::keyboard_types::{Code, Location}};

    /// Row 694: Cmd+X with the caret in a hex box deleted the selected shapes.
    #[test]
    fn a_chord_that_edits_text_is_the_text_boxes_and_the_rest_stay_the_apps() {
        let ch = |c: &str, shift, alt| chord_edits_text(&Key::Character(c.into()), shift, alt);
        for c in ["a", "c", "x", "v", "z", "A", "C", "X", "V", "Z"] {
            assert!(ch(c, false, false), "Cmd+{c}");
            assert!(!ch(c, false, true), "Cmd+Alt+{c}");
        }
        assert!(ch("Z", true, false), "redo");
        assert!(ch("V", true, false), "paste as plain text");
        for c in ["A", "C", "X"] { assert!(!ch(c, true, false), "Shift+Cmd+{c}"); }
        for c in ["s", "o", "n", "g", "p", "y", "0", "="] { assert!(!ch(c, false, false), "Cmd+{c}"); }
        for k in [Key::Backspace, Key::Delete, Key::Home, Key::End,
                  Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown] {
            assert!(chord_edits_text(&k, false, false), "{k:?}");
            assert!(chord_edits_text(&k, true, true), "{k:?}");
        }
        for k in [Key::Enter, Key::Escape, Key::Tab] { assert!(!chord_edits_text(&k, false, false), "{k:?}"); }
    }

    /// Bug 8: Ctrl+S while typing went to the session, which dropped it.
    #[test]
    fn a_save_while_typing_is_a_save_and_a_plain_s_is_a_letter() {
        let takes = |c: &str, cmd| typing_takes(&Key::Character(c.into()), cmd);
        for c in ["s", "S"] {
            assert_eq!(takes(c, true), TypingTakes::Save, "Ctrl+{c}");
            assert_eq!(takes(c, false), TypingTakes::Session, "{c}");
        }
        assert_eq!(takes("v", true), TypingTakes::Paste);
        for c in ["a", "c", "x", "z", "p", "q", "w", "n"] {
            assert_eq!(takes(c, true), TypingTakes::Session, "Ctrl+{c}");
        }
        assert_eq!(typing_takes(&Key::Enter, true), TypingTakes::Session);
    }

    /// Bugs 12 and 13: Ctrl+P and Ctrl+Q were left to the browser.
    #[test]
    fn print_and_quit_are_the_apps_keys() {
        for c in ["p", "P"] { assert_eq!(dialog_chord(c, false, false), Some("open_print_dialog")); }
        for c in ["q", "Q"] { assert_eq!(dialog_chord(c, false, false), Some("quit")); }
        assert_eq!(dialog_chord("p", true, false), None, "Ctrl+Shift+P is the browser's");
        for c in ["s", "o", "z", "="] { assert_eq!(dialog_chord(c, false, false), None, "{c} has its own arm"); }
    }

    /// An undo after a click on a checkbox is the drawing's.
    #[test]
    fn a_checkbox_a_slider_and_a_menu_hold_no_text() {
        for t in ["", "text", "number", "search", "password"] { assert!(holds_text("INPUT", t), "{t}"); }
        assert!(holds_text("TEXTAREA", ""));
        for t in ["checkbox", "radio", "range", "color", "button", "submit", "reset", "file", "image"] {
            assert!(!holds_text("INPUT", t), "{t}");
        }
        for t in ["SELECT", "BUTTON", "DIV"] { assert!(!holds_text(t, ""), "{t}"); }
        for t in ["", "text", "number", "search"] { assert!(enter_leaves("INPUT", t), "{t}"); }
        assert!(!enter_leaves("TEXTAREA", ""), "there it is a line break");
        for t in ["checkbox", "radio", "range"] { assert!(!enter_leaves("INPUT", t), "{t}"); }
        assert!(!enter_leaves("SELECT", ""));
    }

    /// Row 187: only ESCAPE runs the mask law. OPACITY.md §Preview
    /// interactions names Escape alone, and the Mac and the engine's key door
    /// (row 186) run it on Escape only; the web ran it on Enter too.
    #[test]
    fn a_button_a_link_a_menu_and_a_long_text_take_an_enter_of_their_own() {
        for (tag, role) in [("BUTTON", ""), ("A", ""), ("SELECT", ""), ("TEXTAREA", ""), ("DIV", "button")] {
            assert!(takes_enter(tag, role), "{tag} {role}");
        }
        for (tag, role) in [("INPUT", ""), ("DIV", ""), ("DIV", "dialog"), ("BODY", "")] {
            assert!(!takes_enter(tag, role), "{tag} {role}");
        }
    }

    /// Row 733: the scope a key is answered in is the dialog's own, as drawn.
    #[test]
    fn the_open_dialog_answers_by_what_is_typed_in_it() {
        use crate::workspace::resolve_key::{DialogKey, KeyChord};
        let st = AppState::new();
        let live = crate::workspace::dock_panel::build_live_state_map(&st);
        let mut ds = crate::interpreter::dialog_state::build_dialog_state(
            "swatch_library_save", &serde_json::Map::new(), &live, &serde_json::Value::Null).expect("the dialog");
        let enter = KeyChord::new("Enter", false, false, false, false);
        ds.state.insert("name".into(), serde_json::json!(""));
        assert_eq!(dialog_answer(&st, &ds, &enter, false, false), DialogKey::Nothing);
        ds.state.insert("name".into(), serde_json::json!("Mine"));
        assert_eq!(dialog_answer(&st, &ds, &enter, false, false), DialogKey::Press("swatch_library_save_save".into()));
    }

    #[test]
    fn enter_leaves_mask_isolation_and_mask_editing_alone_and_escape_exits_them() {
        use crate::document::model::EditingTarget;
        use crate::workspace::app_state::TabState;
        let mut st = AppState::new();
        st.tabs.push(TabState::new());
        st.active_tab = st.tabs.len() - 1;
        let set = |st: &mut AppState| {
            let m = &mut st.tab_mut().unwrap().model;
            m.mask_isolation_path = Some(vec![0, 0]);
            m.editing_target = EditingTarget::Mask(vec![0, 0]);
        };
        let read = |st: &mut AppState| {
            let m = &st.tab_mut().unwrap().model;
            (m.mask_isolation_path.clone(), m.editing_target.clone())
        };
        set(&mut st);
        escape_or_enter(&mut st, false);
        assert_eq!(read(&mut st), (Some(vec![0, 0]), EditingTarget::Mask(vec![0, 0])),
                   "Enter changes neither mask mode");
        escape_or_enter(&mut st, true);
        assert_eq!(read(&mut st), (None, EditingTarget::Mask(vec![0, 0])),
                   "the control: Escape exits isolation first");
    }

    /// Row 201: the Escape ORDER. An armed pick takes it before a capturing
    /// tool and before the canvas (whose path runs the mask law); all four
    /// input pairs, so moving the pick below either reds.
    #[test]
    fn an_armed_pick_takes_the_escape_before_a_tool_session_and_the_canvas() {
        assert_eq!(escape_taker(true, true), EscapeTaker::Pick, "before a tool's session");
        assert_eq!(escape_taker(true, false), EscapeTaker::Pick, "before the canvas and its mask law");
        assert_eq!(escape_taker(false, true), EscapeTaker::ToolSession);
        assert_eq!(escape_taker(false, false), EscapeTaker::Canvas);
    }

    /// Row 198 (GRADIENT.md EYEDROPPER_BUTTON): an Escape while the
    /// eyedropper's pick is armed cancels the pick and nothing else sees it,
    /// as the engine's key door does
    /// (`escape_through_the_key_door_cancels_an_armed_eyedropper_pick_first`).
    /// `keydown` asks `try_cancel_gradient_pick` before any other Escape path.
    #[test]
    fn an_armed_eyedropper_pick_takes_the_escape_and_isolation_stays() {
        use crate::workspace::app_state::TabState;
        let mut st = AppState::new();
        st.tabs.push(TabState::new());
        st.active_tab = st.tabs.len() - 1;
        st.tab_mut().unwrap().model.mask_isolation_path = Some(vec![0, 0]);
        assert!(!st.try_cancel_gradient_pick(), "unarmed, the Escape is not the pick's");
        st.gradient_panel.picking = true;
        assert!(st.try_cancel_gradient_pick(), "armed, the Escape is the pick's");
        assert!(!st.gradient_panel.picking, "and it cancels the pick");
        assert_eq!(st.tab_mut().unwrap().model.mask_isolation_path, Some(vec![0, 0]),
                   "nothing else saw it: isolation stays");
        assert!(!st.try_cancel_gradient_pick(), "the next Escape is ordinary");
    }

    /// A key as a browser says it, with no browser.
    struct Pressed(&'static str, Modifiers);
    impl ModifiersInteraction for Pressed { fn modifiers(&self) -> Modifiers { self.1 } }
    impl HasKeyboardData for Pressed {
        fn key(&self) -> Key { Key::Character(self.0.into()) }
        fn code(&self) -> Code { Code::Unidentified }
        fn location(&self) -> Location { Location::Standard }
        fn is_auto_repeating(&self) -> bool { false }
        fn is_composing(&self) -> bool { false }
        fn as_any(&self) -> &dyn std::any::Any { self }
    }

    /// Row 840, HAND_TOOL.md "Edge cases": while Space lends the Hand, another tool's key
    /// does nothing, through the app's own two key handlers. The Mac's twin is
    /// `anotherToolsKeyDoesNothingWhileSpaceLendsTheHand`.
    #[test]
    fn row840_another_tools_key_does_nothing_while_space_lends_the_hand() {
        use crate::tools::tool::ToolKind;
        fn nothing() -> Element { rsx! {} }
        let mut dom = VirtualDom::new(nothing);
        dom.rebuild_in_place();
        dom.in_scope(ScopeId::APP, || {
            let app = Rc::new(RefCell::new(AppState::new()));
            let on = app.clone();
            let act: Rc<RefCell<dyn FnMut(Box<dyn FnOnce(&mut AppState)>)>> =
                Rc::new(RefCell::new(move |f: Box<dyn FnOnce(&mut AppState)>| f(&mut on.borrow_mut())));
            let mut down = make_keydown_handler(act.clone(), app.clone(), Signal::new(0), Signal::new(None));
            let mut up = make_keyup_handler(act, app.clone());
            let key = |k, m| Event::new(Rc::new(KeyboardData::new(Pressed(k, m))), true);
            let tool = || app.borrow().active_tool;
            app.borrow_mut().set_tool(ToolKind::Pen);
            down(key("z", Modifiers::empty()));
            assert_eq!(tool(), ToolKind::Zoom, "control: with no Space the key takes its tool");
            down(key("p", Modifiers::empty()));
            for (k, m) in [("z", Modifiers::empty()), ("V", Modifiers::SHIFT), ("h", Modifiers::empty())] {
                down(key(" ", Modifiers::empty()));
                assert_eq!(tool(), ToolKind::Hand, "control: Space lends the Hand");
                down(key(k, m));
                assert_eq!(tool(), ToolKind::Hand, "{k}: the Hand stays");
                up(key(k, m));
                up(key(" ", Modifiers::empty()));
                assert_eq!(tool(), ToolKind::Pen, "{k}: the tool before Space comes back");
            }
            down(key("z", Modifiers::empty()));
            assert_eq!(tool(), ToolKind::Zoom, "after Space the key takes its tool again");
            // The Hand by its own key is lent by nobody.
            down(key("h", Modifiers::empty()));
            down(key(" ", Modifiers::empty()));
            down(key("p", Modifiers::empty()));
            assert_eq!(tool(), ToolKind::Pen);
        });
    }

    // The allowlist's two members, and the reason each is on it.
    #[test]
    fn the_root_wrapper_and_the_canvas_are_app_surfaces() {
        assert!(is_app_key_surface("DIV", APP_ROOT_ID));
        assert!(is_app_key_surface("CANVAS", CANVAS_ID));
    }

    #[test]
    fn no_focused_element_is_an_app_surface() {
        // Body / HTML is where focus sits before anything claims it; no
        // element owns a default action there, so there is none to take.
        assert!(is_app_key_surface("BODY", ""));
        assert!(is_app_key_surface("HTML", ""));
        assert!(is_app_key_surface("body", ""));   // tag case is normalized
    }

    // THE REGRESSION PIN. A focused <button> activates on Enter natively —
    // that is how the keyboard clicks a dialog's OK, a dialog's close X, a
    // native button (e.g. the pane Restore button). NOT an app surface, so the
    // handler must leave
    // Enter's default alone while it has focus.
    #[test]
    fn a_focused_button_is_not_an_app_surface() {
        assert!(!is_app_key_surface("BUTTON", ""));          // dialog OK/Cancel
        assert!(!is_app_key_surface("BUTTON", "pane_restore")); // a native button
        assert!(!is_app_key_surface("A", "help_link"));      // links activate too
        assert!(!is_app_key_surface("SUMMARY", ""));         // and <details>
    }

    #[test]
    fn focused_fields_are_not_app_surfaces() {
        // The same law that keeps a field's commit-on-Enter working: Chrome
        // delivers the field's `change` as part of Enter's default action.
        assert!(!is_app_key_surface("INPUT", "stk_weight"));
        assert!(!is_app_key_surface("TEXTAREA", ""));
        assert!(!is_app_key_surface("SELECT", "stk_end_arrowhead"));
    }

    #[test]
    fn a_focusable_panel_div_is_not_an_app_surface() {
        // Icon-buttons are focusable divs that synthesize their own click.
        // They are not on the allowlist: only the two named surfaces are, so
        // a widget kind added later cannot silently lose its own key handling.
        assert!(!is_app_key_surface("DIV", "stk_link_arrowhead_scale"));
        assert!(!is_app_key_surface("DIV", ""));
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_dialog_tab_tests {
    use super::{focused_element, tab_goes_round};
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    /// `body` in a dialog's box, with a button before the dialog and one behind.
    fn shown(body: &str) -> web_sys::Element {
        let doc = web_sys::window().unwrap().document().unwrap();
        let page = doc.create_element("div").unwrap();
        page.set_inner_html(&format!(
            "<button id=before>b</button><div id=dlg role=dialog tabindex=-1>{body}</div><button id=behind>b</button>"));
        doc.body().unwrap().append_child(&page).unwrap();
        page
    }

    /// Tab with the keys on `from` (on nothing, for a name that is not there):
    /// the id that has them then, or "-" where the browser's own step stands.
    fn step(page: &web_sys::Element, from: &str, back: bool) -> String {
        let el = |id: &str| page.query_selector(&format!("#{id}")).unwrap().map(|e| e.dyn_into::<web_sys::HtmlElement>().unwrap());
        if let Some(at) = focused_element() { at.blur().unwrap(); }
        if let Some(from) = el(from) {
            from.focus().unwrap();
            assert_eq!(focused_element().map(|e| e.id()), Some(from.id()), "control: the focus is there");
        }
        if tab_goes_round(&el("dlg").unwrap(), back) { focused_element().unwrap().id() } else { "-".into() }
    }

    /// Row 738: Tab goes round inside an open dialog, both ways.
    #[wasm_bindgen_test]
    fn tab_goes_round_inside_a_dialog() {
        let page = shown("<button id=x>x</button><input id=name><div id=icon tabindex=0>i</div><button id=ok>OK</button>");
        assert_eq!(step(&page, "ok", false), "x", "past the last control comes the first");
        assert_eq!(step(&page, "x", true), "ok", "before the first control comes the last");
        for (from, back) in [("x", false), ("name", false), ("icon", false), ("name", true), ("icon", true), ("ok", true)] {
            assert_eq!(step(&page, from, back), "-", "from {from}, back={back}: the browser's own step stays inside");
        }
        // The dialog's box has the keys when it opens.
        assert_eq!(step(&page, "dlg", false), "x");
        assert_eq!(step(&page, "dlg", true), "ok");
        // A focus that was left behind the dialog comes in.
        for from in ["before", "behind", "nobody"] {
            assert_eq!(step(&page, from, false), "x", "from {from}");
            assert_eq!(step(&page, from, true), "ok", "from {from}");
        }
        page.remove();
    }

    /// A control that the browser's Tab passes by is no first or last one.
    #[wasm_bindgen_test]
    fn a_control_that_tab_passes_by_is_not_the_dialogs_edge() {
        let page = shown("<button id=o1 disabled>-</button><input id=o2 style='display:none'><div id=o3 tabindex=-1>-</div>\
            <button id=o4 style='visibility:hidden'>-</button><span style='display:none'><button id=o5>-</button></span>\
            <button id=first>a</button><button id=last>z</button>\
            <button id=p1 disabled>-</button><input id=p2 style='display:none'><div id=p3 tabindex=-1>-</div>\
            <button id=p4 style='visibility:hidden'>-</button><span style='display:none'><button id=p5>-</button></span>");
        assert_eq!(step(&page, "last", false), "first");
        assert_eq!(step(&page, "first", true), "last");
        assert_eq!(step(&page, "first", false), "-");
        assert_eq!(step(&page, "last", true), "-");
        page.remove();
        let page = shown("<p>Nothing to press here.</p><button id=off disabled>-</button>");
        assert_eq!(step(&page, "dlg", false), "dlg", "with no control the box keeps the keys");
        assert_eq!(step(&page, "dlg", true), "dlg");
        page.remove();
    }

    /// The radio buttons of one name are ONE stop: the checked one, or any while
    /// none is.
    #[wasm_bindgen_test]
    fn a_group_of_radio_buttons_is_one_stop() {
        let radio = |id: &str, name: &str, on: &str| format!("<input type=radio id={id} name={name} {on}>");
        let all = [radio("a1", "a", ""), radio("a2", "a", "checked"), radio("a3", "a", ""), "<button id=mid>m</button>".into(),
            radio("z1", "z", "checked"), radio("z2", "z", ""), radio("z3", "z", "")].concat();
        let page = shown(&all);
        assert_eq!(step(&page, "z1", false), "a2", "from the last group's checked one to the first group's");
        assert_eq!(step(&page, "a2", true), "z1");
        assert_eq!(step(&page, "a2", false), "-");
        assert_eq!(step(&page, "z1", true), "-");
        page.remove();
        let page = shown(&all.replace("checked", ""));
        assert_eq!(step(&page, "z1", false), "a1", "none is checked, and the focus is on the group's first");
        assert_eq!(step(&page, "a3", true), "z3", "none is checked, and the focus is on the group's last");
        page.remove();
        // Without a name each is a stop of its own.
        let page = shown("<input type=radio id=u1><input type=radio id=u2 checked><input type=radio id=u3>");
        assert_eq!(step(&page, "u2", false), "-");
        assert_eq!(step(&page, "u3", false), "u1");
        assert_eq!(step(&page, "u1", true), "u3");
        page.remove();
    }

    /// The word in the box that Tab comes round to is selected, as the browser's
    /// own Tab selects it.
    #[wasm_bindgen_test]
    fn tab_round_to_a_box_selects_its_word() {
        let page = shown("<input id=name value=word><button id=ok>OK</button>");
        assert_eq!(step(&page, "ok", false), "name");
        let input: web_sys::HtmlInputElement = focused_element().unwrap().dyn_into().unwrap();
        assert_eq!((input.selection_start().unwrap(), input.selection_end().unwrap()), (Some(0), Some(4)));
        page.remove();
    }
}
