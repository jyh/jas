#[cfg(test)]
mod overlay_corpus_test;
#[cfg(test)]
mod overlay_seam_test;

pub mod tool;
pub mod text_edit;
pub mod text_measure;
pub mod snapping;
pub mod yaml_tool;
pub mod type_tool;
pub mod type_on_path_tool;

/// The APP-GLOBAL rich clipboard (tspan runs, not flat text), behind the same
/// shape `clipboard_write` below already uses for the flat one.
///
/// ⭐ ROW DU: `workspace::clipboard` is `#[cfg(feature = "web")]` because it
/// talks to the BROWSER clipboard through `web_sys`. Off the web there is no
/// rich clipboard yet, so a rich paste finds nothing and the caller falls
/// through to its flat-insert path -- the same behaviour the web build already
/// has on a first paste, not a silently different one.
#[cfg(feature = "web")]
fn rich_clipboard_read_matching(text: &str)
    -> Option<Vec<crate::geometry::tspan::Tspan>>
{
    crate::workspace::clipboard::rich_clipboard_read_matching(text)
}
#[cfg(not(feature = "web"))]
fn rich_clipboard_read_matching(_text: &str)
    -> Option<Vec<crate::geometry::tspan::Tspan>>
{
    None
}

#[cfg(feature = "web")]
fn rich_clipboard_write(text: String, payload: Vec<crate::geometry::tspan::Tspan>) {
    crate::workspace::clipboard::rich_clipboard_write(text, payload);
}
#[cfg(not(feature = "web"))]
fn rich_clipboard_write(_text: String, _payload: Vec<crate::geometry::tspan::Tspan>) {}

thread_local! {
    /// The text a typing session's Copy or Cut last asked to put on the system
    /// clipboard, for a host that owns that clipboard ([`take_copied_text`]).
    static COPIED_TEXT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// A typing session's Copy or Cut: to the system clipboard in a browser (best
/// effort, silent on failure), and to the host that asks for it elsewhere.
fn clipboard_write(text: String) {
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let promise = window.navigator().clipboard().write_text(&text);
        let _ = wasm_bindgen_futures::JsFuture::from(promise);
    }
    COPIED_TEXT.with(|c| *c.borrow_mut() = Some(text));
}

/// What [`clipboard_write`] was last given, taken once: the engine's reply hands
/// it to the shell, which owns the system clipboard there.
pub fn take_copied_text() -> Option<String> {
    COPIED_TEXT.with(|c| c.borrow_mut().take())
}

/// Row 532 (TYPE_TOOL.md, Edit commands while typing): run the Edit command
/// `action` in `tool`'s typing session, as its key does. `false`, with nothing
/// run, when no session is open, when no command chord is bound to `action`, or
/// when the tool declines that chord (a Save; a Paste, whose text the clipboard
/// route brings): the command is then the document's, as ever.
pub fn run_in_text_session(tool: &mut dyn tool::CanvasTool, model: &mut crate::document::model::Model,
                           action: &str) -> bool {
    if !tool.is_editing() { return false; }
    let Some(chord) = crate::workspace::resolve_key::command_chord(action) else { return false };
    tool.on_key_event(model, &chord.key, tool::KeyMods { shift: chord.shift, ctrl: true, alt: chord.alt, meta: false })
}
