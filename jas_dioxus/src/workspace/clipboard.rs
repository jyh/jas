//! Clipboard and file I/O functions extracted from `app.rs`.
//!
//! These are free functions that take `Rc<RefCell<AppState>>` and `Signal<u64>`
//! as parameters; they do not use Dioxus context.
//!
//! # Rich clipboard
//!
//! The browser's async clipboard API reliably supports only `text/plain`
//! for cross-app transfer; writing custom MIME types (such as
//! `application/x-jas-tspans`) requires user activation plus browser-
//! specific permission flows and often fails silently. To still deliver
//! cross-element rich paste within one tab, we keep an app-global
//! [`RICH_CLIPBOARD`] cache (the flat text plus the source tspan list)
//! alongside the OS clipboard's plain text. Paste flow:
//!
//! 1. System clipboard supplies the flat text string.
//! 2. If the cache's flat text matches, paste the cached tspans.
//! 3. Otherwise fall back to flat insert.
//!
//! Cross-tab / cross-app paste stays plain text; the serializers in
//! `geometry::tspan` (`tspans_to_json_clipboard` / `tspans_to_svg_fragment`)
//! are kept ready for the follow-up that wires the Web Clipboard API's
//! multi-format write once the feature-flag churn is worth it.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use super::app_state::{AppState, TabState};
use crate::document::document::Document;
use crate::document::model::Model;
use crate::geometry::element::{CommonProps, LayerElem, Element as GeoElement};
use crate::geometry::svg::{document_to_svg, svg_to_document};
use crate::geometry::tspan::Tspan;

thread_local! {
    /// App-global cache of the last rich-copied selection. Key is the
    /// flat text of the copy; value is the tspan list with all
    /// per-range overrides preserved. Consumed on paste when the OS
    /// clipboard's flat text still matches. Unlike the session-scoped
    /// tspan clipboard on `TextEditSession`, this one survives
    /// session boundaries — copy from one Text element, end the
    /// session, click into another element, paste still preserves
    /// overrides.
    static RICH_CLIPBOARD: RefCell<Option<(String, Vec<Tspan>)>> = RefCell::new(None);
}

/// Publish a rich-clipboard payload: the flat text (mirrored to the
/// OS clipboard) plus the source tspan list. Callers cut/copy from
/// the type tool. Cross-app paste will see only the flat text; same-
/// app paste can reconstruct the tspans.
pub(crate) fn rich_clipboard_write(flat: String, tspans: Vec<Tspan>) {
    RICH_CLIPBOARD.with(|c| *c.borrow_mut() = Some((flat, tspans)));
}

/// Try to retrieve a rich-clipboard tspan list matching `flat`. Used
/// by the paste pipeline: when the OS clipboard's plain-text content
/// matches the most recent rich copy, we splice the cached tspans
/// instead of flat-inserting. Returns `None` on any mismatch.
pub(crate) fn rich_clipboard_read_matching(flat: &str) -> Option<Vec<Tspan>> {
    RICH_CLIPBOARD.with(|c| {
        c.borrow().as_ref().and_then(|(f, t)| {
            if f == flat { Some(t.clone()) } else { None }
        })
    })
}

#[cfg(test)]
pub(crate) fn _clear_rich_clipboard_for_test() {
    RICH_CLIPBOARD.with(|c| *c.borrow_mut() = None);
}

#[cfg(test)]
mod rich_clipboard_tests {
    use super::*;
    use crate::geometry::tspan::Tspan;

    fn bold(s: &str) -> Tspan {
        Tspan {
            content: s.into(),
            font_weight: Some("bold".into()),
            ..Tspan::default_tspan()
        }
    }

    #[test]
    fn write_then_read_matching_returns_tspans() {
        _clear_rich_clipboard_for_test();
        let tspans = vec![bold("X")];
        rich_clipboard_write("X".into(), tspans.clone());
        let back = rich_clipboard_read_matching("X").expect("hit");
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn read_matching_none_for_mismatched_text() {
        _clear_rich_clipboard_for_test();
        rich_clipboard_write("foo".into(), vec![bold("foo")]);
        assert!(rich_clipboard_read_matching("bar").is_none());
    }

    #[test]
    fn read_matching_none_when_empty() {
        _clear_rich_clipboard_for_test();
        assert!(rich_clipboard_read_matching("anything").is_none());
    }

    #[test]
    fn later_write_replaces_earlier() {
        _clear_rich_clipboard_for_test();
        rich_clipboard_write("a".into(), vec![bold("a")]);
        rich_clipboard_write("b".into(), vec![bold("b")]);
        assert!(rich_clipboard_read_matching("a").is_none());
        assert_eq!(
            rich_clipboard_read_matching("b").unwrap()[0].content,
            "b"
        );
    }
}

/// THE COPY PAYLOAD — the Rust half, after the internal clipboard was deleted.
///
/// LAYER_STRUCTURE.md §8 confirmed the internal clipboard and found the
/// divergence D4/D5 that killed it (ratified 2026-07-28: Swift is canon).
/// `TabState.clipboard` is gone, so these probes no longer characterize a
/// `Vec<Element>` payload — they characterize the ONE payload Rust now writes,
/// `selection_to_svg`, which is the same shape Swift's `copySelection` writes.
///
/// **§8.5 recorded a mutation-proof gap: the order probe REPRODUCED the copy
/// expression rather than calling it, so a change at any of the five copy sites
/// would not be caught. That gap is CLOSED here** — there is no expression left
/// to reproduce, and both probes drive the production `selection_to_svg`
/// through a real `AppState`.
///
/// **NAMED GAP, still open and stated before the evidence.** The clipboard READ
/// in `clipboard_read_and_paste` remains unreachable from `cargo test --lib`:
/// it sits in a `spawn_local` closure (a wasm-only executor) over an
/// `Rc<RefCell<AppState>>` and a Dioxus `Signal`, neither constructible outside
/// a Dioxus runtime. Everything BELOW that read is now
/// `op_apply::paste_clipboard_text_into`, which the shared corpus family
/// `paste_clipboard_text.json` drives in both ports. So what is unwatched in
/// Rust is exactly: "does the string handed to the dispatch come from the
/// system clipboard". Swift's equivalent IS watched — its pasteboard is
/// injectable (`ClipboardTextPasteTests`).
#[cfg(test)]
mod copy_payload_tests {
    use super::*;
    use crate::document::document::{Document, ElementSelection};
    // `translate_element` moved out of the module-level imports when the paste
    // sink became a thin caller (it is `paste_fragment_into`'s business now);
    // these probes still drive it directly, so they import it themselves.
    use crate::geometry::element::translate_element;
    use crate::geometry::element::{
        Color, CommonProps, Element, Fill, LayerElem, RectElem,
    };

    /// Drive the PRODUCTION copy payload: build a real `AppState` around `doc`
    /// and call `selection_to_svg`, the single expression every copy site now
    /// hands to `clipboard_write`.
    fn copy_payload_svg(doc: Document) -> String {
        let mut st = AppState::new();
        st.tabs.clear();
        st.tabs.push(TabState::with_model(Model::new(doc, None)));
        st.active_tab = 0;
        selection_to_svg(&st).expect("a non-empty selection produces a payload")
    }

    fn rect(x: f64, y: f64, id: &str) -> Element {
        Element::Rect(RectElem {
            x,
            y,
            width: 10.0,
            height: 10.0,
            rx: 0.0,
            ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps {
                id: Some(id.to_string()),
                ..CommonProps::default()
            },
            fill_gradient: None,
            stroke_gradient: None,
        })
    }

    /// Two NAMED layers, one element each, both selected — the shape the brief's
    /// central claim is about.
    fn two_layer_doc() -> Document {
        let sky = Element::Layer(LayerElem {
            children: vec![Rc::new(rect(0.0, 0.0, "r-sky"))],
            common: CommonProps {
                name: Some("Sky".to_string()),
                ..CommonProps::default()
            },
            ..LayerElem::default()
        });
        let ground = Element::Layer(LayerElem {
            children: vec![Rc::new(rect(100.0, 100.0, "r-ground"))],
            common: CommonProps {
                name: Some("Ground".to_string()),
                ..CommonProps::default()
            },
            ..LayerElem::default()
        });
        Document {
            layers: vec![sky, ground],
            selected_layer: 0,
            selection: vec![
                ElementSelection::all(vec![0, 0]),
                ElementSelection::all(vec![1, 0]),
            ],
            ..Document::default()
        }
    }

    /// The x-coordinates a copy payload round-trips to, in payload order.
    /// The SVG codec scales pt -> px (x4/3) and back at 4 decimals, so a
    /// coordinate returns within ~2.5e-5 — the tolerance below is DERIVED from
    /// that, not guessed (LAYER_STRUCTURE.md §8.3, "a transport property").
    fn payload_xs(doc: Document) -> Vec<f64> {
        let back = crate::geometry::svg::svg_to_document(&copy_payload_svg(doc));
        assert_eq!(
            back.layers.len(),
            1,
            "the copy payload must be ONE layer; got {}",
            back.layers.len()
        );
        assert!(
            back.layers[0].common().name.as_deref().unwrap_or("").is_empty(),
            "the copy payload's layer is named {:?}; an in-app copy must emit an \
             UNNAMED layer, which is why 'Paste, preserving layers' cannot bite \
             on it",
            back.layers[0].common().name
        );
        back.layers[0]
            .children()
            .expect("a layer has children")
            .iter()
            .map(|c| match &**c {
                Element::Rect(r) => r.x,
                _ => f64::NAN,
            })
            .collect()
    }

    /// THE FINDING THAT SETTLES Q2/Q3 FOR RUST, now measured on the ONLY
    /// payload Rust writes. A copy spanning two NAMED layers produces ONE
    /// UNNAMED layer holding both elements — the payload has nowhere to record
    /// which layer each came from, so the flattening is total at COPY and no
    /// paste-side mode can undo it. Identical in shape to Swift's
    /// `copySelection`, which builds `Document(layers: [Layer(children:)])`.
    #[test]
    fn copy_payload_is_one_unnamed_layer_carrying_no_layer_identity() {
        let xs = payload_xs(two_layer_doc());
        // MANDATORY VALUE ASSERTION: say which elements, by geometry, so this
        // cannot pass on an empty or wrong-shaped payload.
        assert_eq!(xs.len(), 2, "expected both selected elements, got {xs:?}");
        for (got, want) in xs.iter().zip([0.0_f64, 100.0]) {
            assert!(
                (got - want).abs() < 1e-3,
                "payload x-coordinates {xs:?}; expected [0, 100] in SELECTION order"
            );
        }
    }

    /// THE CROSS-PORT CONTRAST, and a recorded divergence (D6).
    /// Rust's `Selection` is `Vec<ElementSelection>` (`document.rs:207`), so the
    /// payload order is the selection's stored order and is DETERMINISTIC across
    /// runs. Swift's is `Set<ElementSelection>` (`Document.swift:175`), so its
    /// payload comes out in per-process hash order — measured at ten different
    /// orders in ten `swift test` processes. Same gesture, different stacking.
    /// Banked for a ruling; this half of the pair is the stable one.
    #[test]
    fn copy_payload_order_is_deterministic_selection_order() {
        let mut children = Vec::new();
        for i in 0..5 {
            children.push(Rc::new(rect(i as f64 * 10.0, 0.0, &format!("r{i}"))));
        }
        let layer = Element::Layer(LayerElem {
            children,
            ..LayerElem::default()
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: (0..5).map(|i| ElementSelection::all(vec![0, i])).collect(),
            ..Document::default()
        };
        // Run it repeatedly: a Vec cannot reorder, and saying so by measurement
        // is the point of the twin.
        for _ in 0..10 {
            let xs = payload_xs(doc.clone());
            assert_eq!(xs.len(), 5, "payload lost elements: {xs:?}");
            for (got, want) in xs.iter().zip([0.0_f64, 10.0, 20.0, 30.0, 40.0]) {
                assert!(
                    (got - want).abs() < 1e-3,
                    "payload order moved: {xs:?}"
                );
            }
        }
    }

    /// §19's GATE, and the reason it is written HERE rather than beside
    /// `Controller::copy_selection`: the selection a duplicate leaves is an
    /// INTERNAL fact until a subsequent Copy emits it. **A gate that checked
    /// the selection and not the clipboard would pass on a fix that left the
    /// leak in place**, because `selection_to_svg` walks `doc.selection` in
    /// stored order and writes the elements in exactly that order.
    ///
    /// Alt-drag-duplicate the NON-CONTIGUOUS pair b=[0,1] and d=[0,3] of four
    /// rects, then Copy. The duplicate's descending walk is load-bearing and
    /// stays, so the document is
    ///
    ///     a@0  b@10  b'@16  c@20  d@30  d'@36
    ///
    /// and the payload must be the two COPIES, front-to-back: **[16, 36]**.
    ///
    /// THE FOUR OUTCOMES, so the assertion cannot be read as merely tidy:
    ///   * `[30, 16]` — what shipped. Reverse document order AND it carries d,
    ///     the SOURCE, because the byproduct recorded `[0,4]` before the later
    ///     insertion at [0,1] shifted d up to index 4.
    ///   * `[16, 30]` — sorted the stale paths. Order fixed, still a source.
    ///   * `[36, 16]` — fixed the paths, kept the descending order.
    ///   * `[16, 36]` — RULED.
    ///
    /// This drives the PRODUCTION mutator and the PRODUCTION payload
    /// expression, so it is the artist's gesture pair and not a reconstruction.
    #[test]
    fn a_duplicate_then_copy_emits_the_copies_in_document_order() {
        use crate::document::controller::Controller;

        let children: Vec<Rc<Element>> = (0..4)
            .map(|i| Rc::new(rect(i as f64 * 10.0, 0.0, &format!("r{i}"))))
            .collect();
        let doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children,
                ..LayerElem::default()
            })],
            selected_layer: 0,
            selection: vec![
                ElementSelection::all(vec![0, 1]),
                ElementSelection::all(vec![0, 3]),
            ],
            ..Document::default()
        };
        let mut model = Model::new(doc, None);
        Controller::copy_selection(&mut model, 6.0, 0.0);

        let xs = payload_xs(model.document().clone());
        assert_eq!(
            xs.len(),
            2,
            "a duplicate of two elements must put two elements on the \
             clipboard; got {xs:?}",
        );
        for (got, want) in xs.iter().zip([16.0_f64, 36.0]) {
            assert!(
                (got - want).abs() < 1e-3,
                "clipboard payload is {xs:?}; expected [16, 36] — the two \
                 COPIES in document order. [30, 16] is the shipped defect \
                 (reverse order, and the second entry is the SOURCE d).",
            );
        }
    }

    /// Q5. A paste is 0 -> N under the cardinality law, so it never duplicates
    /// an id (ruled 2026-07-28): what the production copy put on the clipboard
    /// lands with the next free number. Until 2026-12-18 both kept the one id.
    #[test]
    fn a_paste_gives_a_taken_id_a_number() {
        let doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(rect(0.0, 0.0, "keel-1"))],
                ..LayerElem::default()
            })],
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        };
        let mut st = AppState::new();
        st.tabs = vec![TabState::with_model(Model::new(doc, None))];
        st.active_tab = 0;
        let payload = selection_to_svg(&st).expect("a selection copies");
        let params = serde_json::Map::from_iter([("clipboard".to_string(), payload.into())]);
        crate::interpreter::renderer::dispatch_action("paste", &params, &mut st);
        let kids: Vec<(Option<&str>, f64)> = st.tab().unwrap().model.document().layers[0].children().unwrap().iter()
            .map(|e| match &**e {
                Element::Rect(r) => (r.common.id.as_deref(), r.x),
                other => panic!("expected a Rect, got {other:?}"),
            }).collect();
        assert_eq!(kids, [(Some("keel-1"), 0.0), (Some("keel-2"), 24.0)]);
    }

    /// Q6. The offset the paste body applies, and `paste_in_place`'s explicit
    /// "no offset". The cross-language `paste_translate` family already pins
    /// `translate_element` itself; this pins the two CALL shapes production uses
    /// — `PASTE_OFFSET` and `0.0` — against the same helper.
    #[test]
    fn paste_offsets_and_paste_in_place_does_not() {
        let src = rect(7.0, 11.0, "r-1");
        match translate_element(&src, 24.0, 24.0) {
            Element::Rect(r) => assert_eq!(
                (r.x, r.y),
                (31.0, 35.0),
                "paste should offset (7,11) by 24 to (31,35)"
            ),
            other => panic!("expected a Rect, got {other:?}"),
        }
        match translate_element(&src, 0.0, 0.0) {
            Element::Rect(r) => assert_eq!(
                (r.x, r.y),
                (7.0, 11.0),
                "paste_in_place moved the element"
            ),
            other => panic!("expected a Rect, got {other:?}"),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// TEST ONLY: what the last [`clipboard_write`] asked the browser to hold.
    /// A test has no browser (`web_sys::window()` is `None`), so without this a
    /// write that was made and one that was dropped read the same (row 376:
    /// web Edit > Copy's bare `doc.copy_selection_to_clipboard` was dropped).
    pub(crate) static LAST_CLIPBOARD_WRITE: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// Write text to the system clipboard (fire-and-forget async).
///
/// The browser's clipboard exists only on wasm. Off it (`cargo test`, a
/// native build) `web_sys::window()` does not return `None`: it PANICS
/// ("cannot access imported statics on non-wasm targets"), so the call is
/// compiled for wasm alone and a native build writes nothing (row 376).
pub(crate) fn clipboard_write(text: String) {
    #[cfg(test)]
    LAST_CLIPBOARD_WRITE.with(|l| *l.borrow_mut() = Some(text.clone()));
    #[cfg(target_arch = "wasm32")]
    if let Some(_window) = web_sys::window() {
        // Fire and forget — spawn to avoid blocking
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(window) = web_sys::window() {
                let _ = wasm_bindgen_futures::JsFuture::from(
                    window.navigator().clipboard().write_text(&text)
                ).await;
            }
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    drop(text);
}

/// Offer a paste to the text being typed: true when a session took it. A
/// clipboard with no text is nothing pasted, and the session's too; artwork is
/// the document's (TYPE_TOOL.md).
pub(crate) fn paste_into_session(st: &mut AppState, text: Option<&str>) -> bool {
    let kind = st.active_tool;
    let Some(tab) = st.tab_mut() else { return false };
    tab.tools.get_mut(&kind).is_some_and(|t| t.is_editing() && t.paste_text(&mut tab.model, text.unwrap_or("")))
}

/// Read text from the system clipboard and paste it into the active tab.
///
/// `offset` is applied to every pasted element in both axes (`paste_in_place`
/// passes 0). `preserve_layers` selects R3 ("Paste, preserving layers") over R2
/// (plain Paste) — see [`crate::document::op_apply::paste_fragment_into`], which
/// holds the whole layer-targeting decision. It is a PARAMETER, not a stored
/// preference: R3 is an explicit command, and a persistent mode that silently
/// changed what Cmd+V does would be the very defect R2 rejects.
///
/// **D4/D5 landed here as a DELETION** (ratified 2026-07-28; Swift is canon).
/// This function used to test for SVG and, failing that, fall back to
/// `TabState.clipboard` — an internal buffer holding the last in-app copy. So
/// pasting NON-SVG TEXT re-pasted stale artwork the artist had not copied and
/// silently discarded the text they had, and pasting with an EMPTY clipboard
/// pasted artwork too. Where a paste came from was decided by INVISIBLE STATE,
/// which is ruling R2 one level up. The fallback is gone and the internal
/// clipboard with it: `TabState.clipboard` had exactly one reader — this — and
/// five writers, so removing the reader left a write-only field, and the five
/// copy sites now write only the system clipboard, exactly as Swift's one does.
///
/// THIN CALLER, deliberately. Everything below the clipboard read is one call to
/// `paste_clipboard_text_into`. LAYER_STRUCTURE.md §8.4 named this function's
/// tail as an unreachable gap — `spawn_local` over an `Rc<RefCell<AppState>>`
/// and a Dioxus `Signal` cannot be driven from `cargo test --lib` — so the lines
/// that decided where pasted artwork lands were asserted on a READING. They are
/// gone from here; both the layer targeting AND the payload dispatch now sit in
/// pure functions the `paste` op verb drives from the shared corpus
/// (`paste_layers.json` and `paste_clipboard_text.json`). What is left here, and
/// still NOT reachable from `cargo test --lib`, is the clipboard read itself.
pub(crate) fn clipboard_read_and_paste(
    app: Rc<RefCell<AppState>>,
    mut revision: Signal<u64>,
    mut dialog_sig: Signal<Option<crate::interpreter::dialog_state::DialogState>>,
    action: &'static str,
) {
    wasm_bindgen_futures::spawn_local(async move {
        let clipboard_text = async {
            let window = web_sys::window()?;
            let clipboard = window.navigator().clipboard();
            let promise = clipboard.read_text();
            let val = wasm_bindgen_futures::JsFuture::from(promise).await.ok()?;
            val.as_string()
        }.await;

        let mut st = app.borrow_mut();
        if st.tab().is_none() {
            return;
        }

        if paste_into_session(&mut st, clipboard_text.as_deref()) {
            drop(st);
            revision += 1;
            return;
        }

        // The paste itself is the ACTION's YAML (`doc.paste`): the read goes
        // in as `param.clipboard` EXACTLY as read (null for an unreadable
        // clipboard, "" for an empty one), and the op layer's one paste law
        // (the run, the SVG-or-text rule, the lock, one undo step) does the
        // rest. The offsets are the YAML's, so no web site carries one.
        // Row 862: a malformed SVG payload returns a deferred `open_dialog`
        // for `open_refused_notice`, applied once the AppState borrow drops.
        let mut params = serde_json::Map::new();
        params.insert("clipboard".into(),
            clipboard_text.map_or(serde_json::Value::Null, serde_json::Value::String));
        let deferred = crate::interpreter::renderer::dispatch_action(action, &params, &mut st);
        drop(st);
        crate::interpreter::renderer::apply_deferred_dialog_effects(&deferred, &app, &mut dialog_sig);
        revision += 1;
    });
}

/// Build SVG string from selected elements for clipboard export. The payload
/// itself is `op_apply::selection_clipboard_svg`, shared with the engine build.
pub(crate) fn selection_to_svg(st: &AppState) -> Option<String> {
    crate::document::op_apply::selection_clipboard_svg(st.tab()?.model.document())
}

/// Save a string to a user-chosen file path via the File System Access
/// API (`window.showSaveFilePicker`). The user picks the destination
/// folder + filename; the file is written directly without going
/// through Downloads. Falls back to `download_file`-style anchor click
/// on browsers without `showSaveFilePicker` (Firefox, Safari).
/// The filename a Save should offer, given the model's current one.
///
/// Mirrors the `"save"` menu arm's rule so Save and Save As cannot disagree
/// about what a document is called.
pub(crate) fn svg_filename_for(current: &str) -> String {
    let base = if current.trim().is_empty() { "drawing" } else { current.trim() };
    if base.to_ascii_lowercase().ends_with(".svg") {
        base.to_string()
    } else {
        format!("{base}.svg")
    }
}

/// Apply the OUTCOME of a Save As to the model. `chosen` is `None` when the
/// artist cancelled — the picker dialog, or the fallback name prompt.
///
/// Returns whether anything changed.
///
/// A CANCELLED SAVE MUST CHANGE NOTHING, and that is the whole reason this is a
/// separate function with its own tests. A fire-and-forget picker cannot tell
/// success from cancellation, so the naive wiring — call the picker, then
/// `mark_saved()` — would mark a document saved that was never written. That
/// silently disarms the unsaved-changes guard, and the artist loses work at the
/// next close. JasSwift has always had this right, because
/// `NSSavePanel.runModal()` returns and it checks the result.
///
/// On success both fields move, matching JasSwift's `saveModelAs`: the document
/// is clean AND it is now called what the artist called it.
pub(crate) fn apply_save_as_outcome(st: &mut AppState, chosen: Option<&str>) -> bool {
    let Some(name) = chosen else { return false };
    let name = svg_filename_for(name);
    let Some(tab) = st.tab_mut() else { return false };
    tab.model.filename = name;
    tab.model.mark_saved();
    // What was just written becomes the version Revert returns to.
    tab.saved_svg = Some(document_to_svg(tab.model.document()));
    true
}

/// File > Save As.
///
/// Wired 2026-07-30 (council O1.1). Until then this port's Save As did
/// NOTHING: `menu_bar.rs` routed it through the pass-through arm into
/// `dispatch_action`, whose declared effect is a bare `- log:`. JasSwift
/// implemented it fully the whole time, so it was a one-port, artist-visible
/// divergence (an earlier fire-and-forget picker helper sat unused and has
/// since been removed).
///
/// TWO PATHS, ONE SEMANTICS. Chromium has `showSaveFilePicker`, so the artist
/// gets a real OS dialog and the file is written where they choose. Firefox and
/// Safari do not, so they are asked for a NAME and the file lands in Downloads.
/// Both paths mean the same thing: name it and it saves, cancel and nothing
/// happens. Nothing escapes the browser sandbox in either case.
///
/// THE CANCEL IS THE WHOLE DIFFICULTY. The picker is asynchronous, so this
/// awaits it rather than firing and forgetting, and applies the outcome through
/// [`apply_save_as_outcome`] — which is separately tested, because marking a
/// cancelled save as saved would disarm the unsaved-changes guard and lose the
/// artist's work at the next close.
#[cfg(feature = "web")]
pub(crate) fn save_document_as(app: Rc<RefCell<AppState>>, mut revision: Signal<u64>) {
    let (svg, suggested) = {
        let st = app.borrow();
        let Some(tab) = st.tab() else { return };
        (
            document_to_svg(tab.model.document()),
            svg_filename_for(&tab.model.filename),
        )
    };

    wasm_bindgen_futures::spawn_local(async move {
        let chosen = pick_save_target(&suggested, &svg).await;
        if chosen.is_none() {
            return; // cancelled: the document stays exactly as it was
        }
        let mut st = app.borrow_mut();
        if apply_save_as_outcome(&mut st, chosen.as_deref()) {
            drop(st);
            revision += 1;
        }
    });
}

/// Ask the browser for a save target, write the content, and answer with the
/// chosen name — or `None` if the artist cancelled.
///
/// Returns the NAME rather than a path: the File System Access API never
/// discloses the directory, and the download fallback has no path at all. The
/// name is what the artist typed and what the title bar should show, which is
/// the same thing JasSwift stores (it keeps `url.path`, so the two ports agree
/// on the leaf name and differ only in what they can know).
#[cfg(feature = "web")]
async fn pick_save_target(suggested: &str, content: &str) -> Option<String> {
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window()?;
    let has_picker = js_sys::Reflect::get(&window, &JsValue::from_str("showSaveFilePicker"))
        .map(|v| v.is_function())
        .unwrap_or(false);

    if !has_picker {
        // Firefox / Safari: no OS dialog exists, so ask for the name instead
        // and download under it. Degraded in DESTINATION, not in meaning.
        let typed = window
            .prompt_with_message_and_default("Save as", suggested)
            .ok()
            .flatten()?;
        let name = typed.trim().to_string();
        if name.is_empty() {
            return None;
        }
        let name = svg_filename_for(&name);
        // A file the browser did not take is not saved: the document stays modified.
        return download_file(&name, content).then_some(name);
    }

    let opts = js_sys::Object::new();
    js_sys::Reflect::set(&opts, &"suggestedName".into(), &suggested.into()).ok()?;
    let picker = js_sys::Reflect::get(&window, &JsValue::from_str("showSaveFilePicker")).ok()?;
    let picker: js_sys::Function = picker.dyn_into().ok()?;
    let promise: js_sys::Promise = picker.call1(&window, &opts).ok()?.dyn_into().ok()?;

    // A rejected promise is the artist pressing Cancel (an AbortError). It is
    // not an error condition and must not be reported as one.
    let handle = JsFuture::from(promise).await.ok()?;

    let create = js_sys::Reflect::get(&handle, &"createWritable".into()).ok()?;
    let create: js_sys::Function = create.dyn_into().ok()?;
    let writable = JsFuture::from(
        create.call0(&handle).ok()?.dyn_into::<js_sys::Promise>().ok()?,
    )
    .await
    .ok()?;

    let write = js_sys::Reflect::get(&writable, &"write".into()).ok()?;
    let write: js_sys::Function = write.dyn_into().ok()?;
    JsFuture::from(
        write
            .call1(&writable, &JsValue::from_str(content))
            .ok()?
            .dyn_into::<js_sys::Promise>()
            .ok()?,
    )
    .await
    .ok()?;

    let close = js_sys::Reflect::get(&writable, &"close".into()).ok()?;
    let close: js_sys::Function = close.dyn_into().ok()?;
    JsFuture::from(close.call0(&writable).ok()?.dyn_into::<js_sys::Promise>().ok()?)
        .await
        .ok()?;

    // The handle knows the leaf name the artist chose; fall back to the
    // suggestion if the property is missing on some implementation.
    let name = js_sys::Reflect::get(&handle, &"name".into())
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| suggested.to_string());
    Some(name)
}

/// Download a string as a file in the browser. Returns whether the browser took
/// it, which is all a page can know. Off wasm nothing is written, as in
/// [`download_bytes`].
pub(crate) fn download_file(filename: &str, content: &str) -> bool {
    #[cfg(test)]
    LAST_DOWNLOAD.with(|l| *l.borrow_mut() =
        Some((filename.to_string(), "image/svg+xml".to_string(), content.as_bytes().to_vec())));
    #[cfg(target_arch = "wasm32")]
    return download_file_in_browser(filename, content).is_some();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (filename, content);
        cfg!(test)
    }
}

#[cfg(target_arch = "wasm32")]
fn download_file_in_browser(filename: &str, content: &str) -> Option<()> {
    let document = web_sys::window()?.document()?;
    let parts = js_sys::Array::new();
    parts.push(&content.into());
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("image/svg+xml");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts).ok()?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
    let a: web_sys::HtmlAnchorElement = document.create_element("a").ok()?.unchecked_into();
    a.set_href(&url);
    a.set_download(filename);
    a.click();
    let _ = web_sys::Url::revoke_object_url(&url);
    Some(())
}

/// Save the active document: File > Save, Ctrl+S, and the Save of the question
/// that closing a changed tab asks. The one place the web app does it, so that
/// each leaves the same behind: the file, a clean document, and that file as
/// the version Revert returns to. A document that no file took stays modified.
pub(crate) fn save_active_document(st: &mut AppState) -> bool {
    st.tab_mut().is_some_and(save_tab)
}

/// Save every document that has changes, each to its own file: Save All in the
/// question that Quit asks. False if a document is still modified afterwards.
pub(crate) fn save_modified_documents(st: &mut AppState) -> bool {
    st.tabs.iter_mut().filter(|t| t.model.is_modified()).fold(true, |all, t| save_tab(t) && all)
}

fn save_tab(tab: &mut super::app_state::TabState) -> bool {
    let svg = document_to_svg(tab.model.document());
    let name = &tab.model.filename;
    let file = if name.ends_with(".svg") { name.clone() } else { format!("{name}.svg") };
    if !download_file(&file, &svg) {
        return false;
    }
    tab.model.mark_saved();
    tab.saved_svg = Some(svg);
    true
}

#[cfg(test)]
thread_local! {
    /// TEST ONLY: what the last [`download_bytes`] handed the browser to save
    /// (file name, MIME type, bytes). A test has no browser, so without this a
    /// download that was made and one that was dropped read the same.
    pub(crate) static LAST_DOWNLOAD: std::cell::RefCell<Option<(String, String, Vec<u8>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Download a binary blob (e.g. PDF) as a file in the browser.
///
/// The browser exists only on wasm. Off it `web_sys::window()` does not return
/// `None`: it PANICS ("cannot access imported statics on non-wasm targets"), so
/// the download is compiled for wasm alone and a native build saves nothing
/// (STATUS-jas row 381; row 376's [`clipboard_write`] is the same class).
pub(crate) fn download_bytes(filename: &str, content: &[u8], mime_type: &str) {
    #[cfg(test)]
    LAST_DOWNLOAD.with(|l| *l.borrow_mut() = Some((filename.to_string(), mime_type.to_string(), content.to_vec())));
    #[cfg(target_arch = "wasm32")]
    download_bytes_in_browser(filename, content, mime_type);
}

#[cfg(target_arch = "wasm32")]
fn download_bytes_in_browser(filename: &str, content: &[u8], mime_type: &str) {
    let window = match web_sys::window() {
        Some(w) => w,
        None => return,
    };
    let document = match window.document() {
        Some(d) => d,
        None => return,
    };
    let u8_arr = js_sys::Uint8Array::new_with_length(content.len() as u32);
    u8_arr.copy_from(content);
    let parts = js_sys::Array::new();
    parts.push(&u8_arr.into());
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime_type);
    let blob = match web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts) {
        Ok(b) => b,
        Err(_) => return,
    };
    let url = match web_sys::Url::create_object_url_with_blob(&blob) {
        Ok(u) => u,
        Err(_) => return,
    };
    let a: web_sys::HtmlAnchorElement = match document.create_element("a") {
        Ok(el) => el.unchecked_into(),
        Err(_) => return,
    };
    a.set_href(&url);
    a.set_download(filename);
    a.click();
    let _ = web_sys::Url::revoke_object_url(&url);
}

/// Export the document as a PDF, a download. Its letters are in this machine's faces
/// where the browser gives them. It asks the person the first time, and its first list
/// of them took from 5 to 154 seconds on one Mac (2026-12-19), so a notice says what is
/// waited for and has a way out. The page is the drawing as it was when asked for.
pub(crate) fn export_pdf(doc: &crate::document::document::Document, brushes: &serde_json::Value, filename: String) {
    use crate::geometry::pdf;
    let asked = {
        let _brushes = crate::algorithms::brush_json::register_brush_libraries(brushes.clone());
        let held = doc.print_preferences.graphics.font_download != crate::document::print_preferences::FontDownload::None;
        if held && super::local_fonts::offered() { pdf::letters_printed(doc) } else { Default::default() }
    };
    if asked.is_empty() {
        let _brushes = crate::algorithms::brush_json::register_brush_libraries(brushes.clone());
        return download_bytes(&filename, &pdf::document_to_pdf(doc), "application/pdf");
    }
    #[cfg(target_arch = "wasm32")]
    {
        let (doc, brushes) = (doc.clone(), brushes.clone());
        wasm_bindgen_futures::spawn_local(async move {
            let given = Rc::new(RefCell::new(super::local_fonts::Given::new()));
            let found = given.clone();
            let work = wasm_bindgen_futures::future_to_promise(async move {
                let faces = super::local_fonts::faces_for(asked).await;
                *found.borrow_mut() = faces;
                Ok(wasm_bindgen::JsValue::NULL)
            });
            {
                let notice = FontsNotice::new();
                let first = notice.as_ref().map_or(work.clone(), |n| js_sys::Promise::race(&js_sys::Array::of2(&work, &n.without)));
                let _ = wasm_bindgen_futures::JsFuture::from(first).await;
            }
            let given = given.take();
            let faces: pdf::Faces = Rc::new(move |font| given.get(font).cloned().unwrap_or_default());
            let _brushes = crate::algorithms::brush_json::register_brush_libraries(brushes);
            download_bytes(&filename, &pdf::document_to_pdf_in(&doc, &faces), "application/pdf");
        });
    }
}

/// What is waited for, at the foot of the window while it lives.
#[cfg(target_arch = "wasm32")]
struct FontsNotice {
    shown: web_sys::Element,
    /// Kept when its button is pressed.
    without: js_sys::Promise,
}

#[cfg(target_arch = "wasm32")]
impl FontsNotice {
    fn new() -> Option<Self> {
        let doc = web_sys::window()?.document()?;
        let shown = doc.create_element("div").ok()?;
        shown.set_id("jas-fonts-wait");
        shown.set_attribute("role", "status").ok()?;
        shown.set_attribute("style", "position:fixed;left:50%;bottom:32px;transform:translateX(-50%);z-index:100000;display:flex;gap:12px;align-items:center;\
            padding:10px 14px;border-radius:6px;font:13px sans-serif;box-shadow:0 2px 12px rgba(0,0,0,0.4);\
            background-color:var(--jas-pane-bg,#333);color:var(--jas-text,#eee)").ok()?;
        shown.set_text_content(Some("Reading this computer's fonts for the PDF. The first time can take a minute or more."));
        let button = doc.create_element("button").ok()?.dyn_into::<web_sys::HtmlElement>().ok()?;
        button.set_text_content(Some("Export without them"));
        shown.append_child(&button).ok()?;
        doc.body()?.append_child(&shown).ok()?;
        let without = js_sys::Promise::new(&mut |pressed, _| button.set_onclick(Some(&pressed)));
        Some(Self { shown, without })
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for FontsNotice {
    fn drop(&mut self) {
        self.shown.remove();
    }
}

/// Trigger a file open dialog and load the file into a new tab.
pub(crate) fn open_file_dialog(
    app: Rc<RefCell<AppState>>,
    revision: Signal<u64>,
    dialog_sig: Signal<Option<crate::interpreter::dialog_view::DialogState>>,
) {
    let window = match web_sys::window() {
        Some(w) => w,
        None => return,
    };
    let document = match window.document() {
        Some(d) => d,
        None => return,
    };
    let input: web_sys::HtmlInputElement = match document.create_element("input") {
        Ok(el) => el.unchecked_into(),
        Err(_) => return,
    };
    input.set_type("file");
    input.set_attribute("accept", ".svg,image/svg+xml").ok();

    let app2 = app.clone();
    let revision2 = revision;
    let dialog_sig2 = dialog_sig;
    let input2 = input.clone();
    let onchange = Closure::wrap(Box::new(move |_evt: web_sys::Event| {
        let files = match input2.files() {
            Some(f) => f,
            None => return,
        };
        let file = match files.get(0) {
            Some(f) => f,
            None => return,
        };
        let filename = file.name();
        let reader = match web_sys::FileReader::new() {
            Ok(r) => r,
            Err(_) => return,
        };
        let reader2 = reader.clone();
        let app3 = app2.clone();
        let mut revision3 = revision2;
        let mut dialog_sig3 = dialog_sig2;
        let onload = Closure::wrap(Box::new(move |_evt: web_sys::Event| {
            let result = match reader2.result() {
                Ok(r) => r,
                Err(_) => return,
            };
            let text = match result.as_string() {
                Some(s) => s,
                None => return,
            };
            // `open_svg_or_refuse` is the codec read plus what OPENING adds:
            // the sheet the file's root states when it declares no pages of
            // its own, then the at-least-one-artboard invariant per
            // ARTBOARDS.md. Without the invariant, current_artboard is {}
            // after open and fit_active_artboard / Cmd+0 silently no-op
            // against a zero rect. (Session restore in session.rs does the
            // same repair on its load path.)
            // A file that is open already comes forward, as on the Mac.
            if app3.borrow_mut().show_open_file(&filename, &text) {
                revision3 += 1;
                return;
            }
            // A file that is not well-formed XML opens no tab, and says so.
            let doc = match crate::geometry::svg::open_svg_or_refuse(&text, &filename) {
                Ok(doc) => doc,
                Err(params) => {
                    crate::interpreter::dialog_view::open_dialog(
                        &mut dialog_sig3, "open_refused_notice", &params, &serde_json::Map::new());
                    revision3 += 1;
                    return;
                }
            };
            let model = Model::new(doc, Some(filename.clone()));
            let mut st = app3.borrow_mut();
            // The bytes just read ARE the saved version -- this is what Revert
            // returns to, standing in for the file JasSwift re-reads by path.
            st.add_tab(TabState::with_model_and_saved(model, Some(text.clone())));
            drop(st);
            // Row 552: notify once on open when the file holds unread features.
            // Saving on the web downloads a new file rather than overwriting,
            // so `can_overwrite` is false.
            if let Some(params) = crate::geometry::svg::svg_unread_notice_params(&text, false) {
                let live_state = serde_json::Map::new();
                crate::interpreter::dialog_view::open_dialog(
                    &mut dialog_sig3,
                    "open_unread_notice",
                    &params,
                    &live_state,
                );
            }
            revision3 += 1;
        }) as Box<dyn FnMut(web_sys::Event)>);
        reader.set_onload(Some(onload.as_ref().unchecked_ref()));
        onload.forget();
        reader.read_as_text(&file).ok();
    }) as Box<dyn FnMut(web_sys::Event)>);
    input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
    onchange.forget();
    input.click();
}

/// Find the address of a panel kind in the layout (first occurrence).
pub(crate) use super::layout_apply::find_panel;

#[cfg(test)]
mod save_as_tests {
    use super::*;

    /// SAVE AS IS THE ONE FILE OPERATION THAT CAN LOSE WORK BY SUCCEEDING TOO
    /// EAGERLY.
    ///
    /// Until council O1.1 (2026-07-30), File > Save As did nothing at all in
    /// this port (an earlier fire-and-forget picker helper sat unused and has
    /// since been removed) while JasSwift implemented it fully. The tempting
    /// wiring is one line — call the picker, then `mark_saved()`. It is wrong:
    /// the picker is asynchronous and the artist may cancel it, and a document
    /// marked saved that was never written will close without warning and take
    /// the work with it.
    ///
    /// So the outcome is applied from a function that is told whether a name
    /// was actually chosen, and these tests pin both answers. The browser
    /// halves — the File System Access picker, and the `prompt` fallback for
    /// Firefox/Safari — cannot be reached from a unit test and are verified by
    /// hand; that is exactly why the decision logic is separated out to where a
    /// test CAN reach it.
    /// A one-tab AppState holding a fresh model, built the way
    /// `copy_payload_tests` builds one: `AppState::new()` alone carries no tab.
    fn state_with_tab(filename: &str) -> AppState {
        let mut st = AppState::new();
        st.tabs.clear();
        let mut model = Model::new(Document::default(), None);
        model.filename = filename.to_string();
        st.tabs.push(TabState::with_model(model));
        st.active_tab = 0;
        st
    }

    /// Commit a real edit, so `is_modified` is true. Setting a default document
    /// over a default document moves no transaction and modifies nothing.
    fn dirty(st: &mut AppState) {
        let doc = Document {
            layers: vec![GeoElement::Layer(LayerElem {
                children: vec![],
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
                color: None, prints: true,
            })],
            ..Document::default()
        };
        st.tab_mut().unwrap().model.with_txn(|m| m.set_document(doc.clone()));
    }

    #[test]
    fn a_cancelled_save_as_changes_nothing() {
        let mut st = state_with_tab("hull.svg");
        dirty(&mut st);
        let before = st.tab().unwrap().model.filename.clone();
        assert!(st.tab().unwrap().model.is_modified(),
                "fixture must start modified or it proves nothing");

        let changed = apply_save_as_outcome(&mut st, None);

        assert!(!changed, "a cancelled Save As must report no change");
        assert_eq!(st.tab().unwrap().model.filename, before, "the name must not move");
        assert!(st.tab().unwrap().model.is_modified(),
                "a cancelled Save As must leave the document MODIFIED -- marking it \
                 clean disarms the close-without-saving guard and loses the work");
    }

    /// The other half, so the rule cannot become "never mark saved".
    #[test]
    fn a_completed_save_as_renames_and_cleans() {
        let mut st = state_with_tab("hull.svg");
        dirty(&mut st);
        assert!(st.tab().unwrap().model.is_modified(), "fixture must start modified");

        let changed = apply_save_as_outcome(&mut st, Some("hull study"));

        assert!(changed);
        assert_eq!(st.tab().unwrap().model.filename, "hull study.svg",
                   "the document takes the artist's name, with the extension \
                    supplied -- JasSwift's saveModelAs sets model.filename too");
        assert!(!st.tab().unwrap().model.is_modified(),
                "a completed Save As leaves the document clean");
    }

    /// Save and Save As must not disagree about what a document is called.
    #[test]
    fn the_extension_rule_matches_the_save_arm() {
        assert_eq!(svg_filename_for("drawing"), "drawing.svg");
        assert_eq!(svg_filename_for("drawing.svg"), "drawing.svg");
        // Case-insensitively, so an artist typing .SVG does not get .SVG.svg.
        assert_eq!(svg_filename_for("Drawing.SVG"), "Drawing.SVG");
        // An empty or whitespace name is not a name.
        assert_eq!(svg_filename_for(""), "drawing.svg");
        assert_eq!(svg_filename_for("   "), "drawing.svg");
        assert_eq!(svg_filename_for("  hull  "), "hull.svg");
    }
}

/// Whether File > Revert should be offered.
///
/// Both conditions are JasSwift's, transliterated: the document must have
/// unsaved changes, and there must be a saved version to return to. Swift
/// spells the second `model.hasFilename`, because on disk
/// a never-saved document has no file; here it is `saved_svg.is_none()`,
/// because in a browser a never-opened, never-saved document has no bytes.
#[cfg(feature = "web")]
pub(crate) fn can_revert(st: &AppState) -> bool {
    match st.tab() {
        Some(tab) => tab.model.is_modified() && tab.saved_svg.is_some(),
        None => false,
    }
}

/// Apply a confirmed Revert, the `doc.revert` effect's web arm: the effects'
/// one law (`effects::revert_document`) over the active tab's saved bytes.
/// Re-open the saved SVG (the document Open gives: the root's sheet, the
/// artboard invariant, not the bare codec read) and install it as ONE undoable
/// transaction, then mark the document clean; nothing when the document is
/// unmodified or the tab holds no saved bytes.
///
/// Returns whether anything changed.
///
/// ONE TRANSACTION, matching JasSwift's `model.editDocument(newDoc)`, whose
/// comment says "self-brackets one undo step" — so the artist can undo a
/// revert. Rewinding the journal to `saved_journal_head` would have produced N
/// undo steps and a different mechanism; JYH ruled for re-parsing the saved
/// bytes at council 2026-07-30 precisely so both ports round-trip through SVG
/// identically, lossiness included.
#[cfg(feature = "web")]
pub(crate) fn apply_revert(st: &mut AppState) -> bool {
    let Some(tab) = st.tab_mut() else { return false };
    let saved = tab.saved_svg.clone();
    crate::interpreter::effects::revert_document(&mut tab.model, saved.as_deref())
}

#[cfg(test)]
mod revert_tests {
    use super::*;

    /// A document with every artboard id blanked. The artboard invariant
    /// mints a fresh random id on each read of a page-less file, so two reads
    /// of the same bytes differ only there.
    fn without_artboard_ids(doc: &Document) -> Document {
        let mut doc = doc.clone();
        for ab in doc.artboards.iter_mut() {
            ab.id = String::new();
        }
        doc
    }

    /// Ctrl+S, the menu and the question on closing all save through
    /// [`save_active_document`]. Until 2026-12-30 Ctrl+S left the old version
    /// for Revert, which then went back to before that save.
    #[test]
    fn a_save_is_the_version_revert_returns_to() {
        let mut st = tab_with_saved(Some("<svg xmlns=\"http://www.w3.org/2000/svg\"/>"));
        let layer = |st: &mut AppState, n: usize| st.tab_mut().unwrap().model.with_txn(|m| {
            let mut doc = m.document().clone();
            doc.layers = vec![crate::document::document::Document::default().layers[0].clone(); n];
            m.set_document(doc);
        });
        layer(&mut st, 2);
        assert!(save_active_document(&mut st));
        assert!(!st.tab().unwrap().model.is_modified());
        layer(&mut st, 3);
        assert!(apply_revert(&mut st));
        assert_eq!(st.tab().unwrap().model.document().layers.len(), 2, "as it was saved, not as it was opened");
    }

    fn tab_with_saved(saved: Option<&str>) -> AppState {
        let mut st = AppState::new();
        st.tabs.clear();
        let mut model = Model::new(Document::default(), None);
        model.filename = "hull.svg".into();
        st.tabs.push(TabState::with_model_and_saved(
            model, saved.map(String::from)));
        st.active_tab = 0;
        st
    }

    fn dirty(st: &mut AppState) {
        let doc = Document {
            layers: vec![GeoElement::Layer(LayerElem {
                children: vec![],
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
                color: None, prints: true,
            })],
            ..Document::default()
        };
        st.tab_mut().unwrap().model.with_txn(|m| m.set_document(doc));
    }

    /// A baseline with IDENTIFIABLE content. An empty `<svg/>` would parse to
    /// the at-least-one-layer invariant, i.e. the same shape the dirtying edit
    /// produces -- a fixture that cannot tell the two states apart proves
    /// nothing, which is how the first draft of this test passed its real
    /// assertions and failed on a claim it could not make.
    const SAVED: &str = r#"<svg xmlns="http://www.w3.org/2000/svg"><rect x="1" y="2" width="3" height="4"/></svg>"#;

    /// BOTH of Revert's guards, because either one alone would offer it in a
    /// state where it means nothing.
    #[test]
    fn revert_is_offered_only_with_changes_and_a_saved_version() {
        // Clean document with a saved version: nothing to revert TO.
        let st = tab_with_saved(Some(SAVED));
        assert!(!can_revert(&st), "an unmodified document has nothing to revert");

        // Modified but never saved: no saved version to return to. This is
        // JasSwift's `Untitled-` guard, in the form a browser can express.
        let mut st = tab_with_saved(None);
        dirty(&mut st);
        assert!(!can_revert(&st),
                "a never-saved document has no baseline -- Revert must stay dark");

        // Both conditions: offered.
        let mut st = tab_with_saved(Some(SAVED));
        dirty(&mut st);
        assert!(can_revert(&st));
    }

    /// A revert discards the changes, leaves the document CLEAN, and is itself
    /// ONE undo step -- so the artist can take it back.
    #[test]
    fn revert_restores_the_baseline_as_one_undoable_step() {
        let mut st = tab_with_saved(Some(SAVED));
        dirty(&mut st);
        let head_before = st.tab().unwrap().model.journal_head();

        assert!(apply_revert(&mut st));

        let tab = st.tab().unwrap();
        assert!(!tab.model.is_modified(), "a completed revert leaves the document clean");
        assert_eq!(tab.model.journal_head(), head_before + 1,
                   "exactly ONE transaction, matching JasSwift's editDocument -- \
                    the artist must be able to undo a revert");
        // Compared in canonical SVG, the house's document equality (Document
        // is not PartialEq).
        assert_eq!(document_to_svg(&without_artboard_ids(tab.model.document())),
                   document_to_svg(&without_artboard_ids(
                       &crate::geometry::svg::open_svg_document(SAVED))),
                   "the document must equal the opened baseline -- the dirtying \
                    edit is gone and the saved rect is back");
    }

    /// A revert returns the document OPEN gives, not the bare codec read.
    /// A file that states its paper on its root and declares no pages opens
    /// on that sheet (`open_svg_document`); reverting to it must land on the
    /// same sheet, not on whatever the codec alone leaves.
    #[test]
    fn revert_lands_on_the_sheet_open_gives() {
        const SHEET: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="5in" height="7in" viewBox="0 0 360 504"><rect x="1" y="2" width="3" height="4"/></svg>"#;
        let opened = crate::geometry::svg::open_svg_document(SHEET);
        let codec = svg_to_document(SHEET);
        // Control: the fixture must tell the two reads apart, or this arm
        // proves nothing about which one Revert uses.
        assert_ne!(format!("{:?}", opened.artboards), format!("{:?}", codec.artboards),
                   "control: Open and the codec must differ on this file");

        let mut st = tab_with_saved(Some(SHEET));
        dirty(&mut st);
        assert!(apply_revert(&mut st));
        assert_eq!(format!("{:?}", without_artboard_ids(st.tab().unwrap().model.document()).artboards),
                   format!("{:?}", without_artboard_ids(&opened).artboards),
                   "Revert must land on the sheet Open gives");
    }

    /// Refusing is not the same as failing: a revert that cannot run must
    /// change nothing at all.
    #[test]
    fn a_refused_revert_changes_nothing() {
        let mut st = tab_with_saved(None);
        dirty(&mut st);
        let head = st.tab().unwrap().model.journal_head();
        assert!(!apply_revert(&mut st));
        assert_eq!(st.tab().unwrap().model.journal_head(), head);
        assert!(st.tab().unwrap().model.is_modified(),
                "a refused revert must leave the changes intact");
    }

    /// Row 374: File > Revert is the YAML action `revert`, whose effect
    /// `doc.revert` reaches `apply_revert` through the generic pipeline the
    /// menu dispatches into. Until then the action only logged, and the menu
    /// called `apply_revert` by name.
    #[test]
    fn the_revert_action_runs_doc_revert_through_the_pipeline() {
        let mut st = tab_with_saved(Some(SAVED));
        dirty(&mut st);
        let head = st.tab().unwrap().model.journal_head();
        let _ = crate::interpreter::renderer::dispatch_action("revert", &serde_json::Map::new(), &mut st);
        let tab = st.tab().unwrap();
        assert!(!tab.model.is_modified(), "the action reverted: clean");
        assert_eq!(tab.model.journal_head(), head + 1, "as ONE undo step");
        assert_eq!(document_to_svg(&without_artboard_ids(tab.model.document())),
                   document_to_svg(&without_artboard_ids(
                       &crate::geometry::svg::open_svg_document(SAVED))));
        // And with nothing to return to, the action changes nothing.
        let mut st = tab_with_saved(None);
        dirty(&mut st);
        let head = st.tab().unwrap().model.journal_head();
        let _ = crate::interpreter::renderer::dispatch_action("revert", &serde_json::Map::new(), &mut st);
        assert_eq!(st.tab().unwrap().model.journal_head(), head, "no saved bytes: nothing ran");
        assert!(st.tab().unwrap().model.is_modified());
    }
}

/// Row 376: THE WEB RUNNER'S BARE VERBS. The schema declares a closed set of
/// bare-string effects (`schema/action.schema.json`); the web's
/// `run_yaml_effect` named only `snapshot` and `close_dialog` and returned
/// having done NOTHING for every other one, so a map arm written for the verb
/// never saw it. Each arm here drives a shipped action whose YAML holds a bare
/// verb, through the same `dispatch_action` the web's menus and dialogs call.
#[cfg(test)]
mod bare_verb_tests {
    use super::*;

    const RECT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg"><rect x="1" y="2" width="3" height="4"/></svg>"#;

    /// One tab holding one rect, selected by Select All (whose YAML is a map
    /// form, `doc.op`, so the setup does not depend on the branch under test).
    fn a_selected_rect() -> AppState {
        let mut st = AppState::new();
        st.tabs.clear();
        st.tabs.push(TabState::with_model_and_saved(
            Model::new(crate::geometry::svg::open_svg_document(RECT), None), None));
        st.active_tab = 0;
        let _ = crate::interpreter::renderer::dispatch_action("select_all", &serde_json::Map::new(), &mut st);
        assert_eq!(st.tab().unwrap().model.document().selection.len(), 1, "CONTROL: the rect is selected");
        st
    }

    fn elements(st: &AppState) -> usize {
        st.tab().unwrap().model.document().layers.iter()
            .map(|l| l.children().map_or(0, |c| c.len())).sum()
    }

    fn take_clipboard() -> Option<String> {
        LAST_CLIPBOARD_WRITE.with(|l| l.borrow_mut().take())
    }

    /// Edit > Copy (`copy`: `- doc.copy_selection_to_clipboard`).
    #[test]
    fn copy_writes_the_selection_to_the_clipboard() {
        let mut st = a_selected_rect();
        let _ = take_clipboard();
        let _ = crate::interpreter::renderer::dispatch_action("copy", &serde_json::Map::new(), &mut st);
        let written = take_clipboard().expect("Copy wrote the clipboard");
        assert!(written.contains("<rect"), "the payload is the selected rect: {written}");
        assert_eq!(elements(&st), 1, "a copy edits nothing");
    }

    /// Delete's orphan confirm, OK (`delete_orphan_confirm_ok`:
    /// `- snapshot`, `- doc.delete_selection`, `- close_dialog`).
    #[test]
    fn the_orphan_delete_ok_deletes_the_selection_as_one_step() {
        let mut st = a_selected_rect();
        let head = st.tab().unwrap().model.journal_head();
        let _ = crate::interpreter::renderer::dispatch_action("delete_orphan_confirm_ok", &serde_json::Map::new(), &mut st);
        assert_eq!(elements(&st), 0, "the OK deleted the selected rect");
        assert_eq!(st.tab().unwrap().model.journal_head(), head + 1, "as one undo step");
    }

    /// Cut's orphan confirm, OK (`cut_orphan_confirm_ok`: `- snapshot`,
    /// `- doc.copy_selection_to_clipboard`, `- doc.delete_selection`,
    /// `- close_dialog`): copied, THEN deleted.
    #[test]
    fn the_orphan_cut_ok_copies_then_deletes() {
        let mut st = a_selected_rect();
        let _ = take_clipboard();
        let _ = crate::interpreter::renderer::dispatch_action("cut_orphan_confirm_ok", &serde_json::Map::new(), &mut st);
        let written = take_clipboard().expect("the cut copied first");
        assert!(written.contains("<rect"), "the payload is the rect it then deleted: {written}");
        assert_eq!(elements(&st), 0, "and deleted it");
    }

    /// The web's two window requests stay its declared nothing (row 374), and
    /// reaching their arm changes nothing.
    #[test]
    fn the_window_requests_do_nothing_on_the_web() {
        let mut st = a_selected_rect();
        let head = st.tab().unwrap().model.journal_head();
        for a in ["close_window", "save_all_then_close"] {
            let _ = crate::interpreter::renderer::dispatch_action(a, &serde_json::Map::new(), &mut st);
        }
        assert_eq!(elements(&st), 1);
        assert_eq!(st.tab().unwrap().model.journal_head(), head);
        assert_eq!(st.tabs.len(), 1);
    }
}
