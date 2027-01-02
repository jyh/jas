//! **W2b-7 — the Paragraph panel's apply law, out from behind `feature = "web"`.**
//!
//! Companion to [`super::character_host`] (W2b-6) and built to the same
//! boundary: **the DOCUMENT write moves into this ungated host; the PANEL
//! DISPLAY write stays web-side.** Before this module the whole law lived in
//! `#[cfg(feature = "web")] workspace::app_state`, so the engine could not
//! reach any of it — `workspace/mod.rs` and `interpreter/mod.rs` both gate
//! their halves. Nothing here is new behaviour; every rule was already
//! implemented web-side and is moved, not re-authored.
//!
//! ## Paragraph apply law across all three ports
//!
//! 1. **Shared reference law:** `workspace_interpreter/paragraph_law.py` states
//!    the Paragraph panel's apply and display law alongside this Rust host and
//!    Swift (`JasSwift/Sources/Interpreter/ParagraphPanelSync.swift` +
//!    `Effects.swift`). All three ports share the fixtures under
//!    `test_fixtures/paragraph_apply/` (`text_anchor.json` and
//!    `single_field_write.json`).
//!
//! 2. **Single-field edits are field-scoped; Reset Panel is whole-panel.**
//!    [`apply_field`] / [`apply_field_value`] writes ONLY the attribute(s) owned
//!    by the edited panel key, preserving every other attribute on each selected
//!    element (`transcripts/PARAGRAPH.md` Selection model rule 5).
//!    [`apply_to_selection`] writes all ten panel-owned wrapper attributes (and
//!    point-text `text-anchor`) from a full [`ParagraphPanelState`] and is used
//!    for Reset Panel (`reset_paragraph_panel`) and explicit whole-panel tests.

use crate::geometry::tspan::Tspan;

/// The Paragraph panel's id: the store scope its keys live in.
/// `workspace/panels/paragraph.yaml`'s own top-level `id`.
pub const PARAGRAPH_PANEL: &str = "paragraph_panel_content";

/// Every panel field whose write reaches the DOCUMENT, spelled as
/// `workspace/panels/paragraph.yaml` declares it.
///
/// ⚠️ **This is 16, while the panel has 15 body inputs.** The sixteenth,
/// `hanging_punctuation`, is reachable only through the panel MENU
/// (`paragraph.yaml`'s `menu:` → `action: toggle_hanging_punctuation`), not
/// through a widget in the panel body. A key list derived from body widgets
/// alone reads 15 and would agree with a host that had dropped it — which is
/// why [`tests::field_keys_partition_the_declared_yaml_state`] partitions the
/// YAML's `state:` block instead of counting widgets.
pub const FIELDS: [&str; 16] = [
    "align_left", "align_center", "align_right",
    "justify_left", "justify_center", "justify_right", "justify_all",
    "bullets", "numbered_list",
    "left_indent", "right_indent", "first_line_indent",
    "space_before", "space_after",
    "hyphenate", "hanging_punctuation",
];

/// True when a write to the Paragraph panel's `key` reaches the selection.
///
/// The panel's `state:` block declares two further keys — `text_selected` and
/// `area_text_selected` — which are DERIVED read-only predicates driving the
/// controls' `disabled:` bindings. They answer false: a write to one must not
/// push an undo step that changes nothing. (They are this panel's analogue of
/// Character's seven `snap_*` flags.)
pub fn is_field_key(key: &str) -> bool {
    FIELDS.contains(&key)
}

/// Paragraph panel state — the sixteen writable fields declared in
/// `workspace/panels/paragraph.yaml`. Written to by the renderer when the user
/// edits a control; read by [`apply_to_selection`] to push the attributes onto
/// the paragraph wrapper tspan(s) inside the selected Text / TextPath element.
#[derive(Debug, Clone)]
pub struct ParagraphPanelState {
    /// Alignment radio group — exactly one of these seven is true.
    pub align_left: bool,
    pub align_center: bool,
    pub align_right: bool,
    pub justify_left: bool,
    pub justify_center: bool,
    pub justify_right: bool,
    pub justify_all: bool,
    /// Single-attr-shared dropdowns; mutually exclusive at write time.
    /// Empty string ⇒ no marker / clears the attribute.
    pub bullets: String,
    pub numbered_list: String,
    pub left_indent: f64,
    pub right_indent: f64,
    /// Signed; negative ⇒ hanging indent.
    pub first_line_indent: f64,
    pub space_before: f64,
    pub space_after: f64,
    pub hyphenate: bool,
    pub hanging_punctuation: bool,
}

impl Default for ParagraphPanelState {
    fn default() -> Self {
        Self {
            align_left: true,
            align_center: false,
            align_right: false,
            justify_left: false,
            justify_center: false,
            justify_right: false,
            justify_all: false,
            bullets: String::new(),
            numbered_list: String::new(),
            left_indent: 0.0,
            right_indent: 0.0,
            first_line_indent: 0.0,
            space_before: 0.0,
            space_after: 0.0,
            hyphenate: false,
            hanging_punctuation: false,
        }
    }
}

impl ParagraphPanelState {
    /// Write ONE field from a YAML-interpreted value. A value of the wrong
    /// JSON type leaves the field alone, as the web renderer's setter did.
    ///
    /// **The two mutual exclusions live here, upstream of the document write.**
    /// Setting an alignment bool true clears the other six (the radio group);
    /// setting a non-empty `bullets` clears `numbered_list` and vice versa,
    /// because both spell the single `jas_list_style` attribute. ⚠️ Setting a
    /// list field to the EMPTY string does *not* clear the other one — empty
    /// means "no marker", and clearing on it would make deselecting bullets
    /// silently also deselect a numbered list.
    pub fn set_field(&mut self, key: &str, v: &serde_json::Value) {
        fn clear_aligns(pp: &mut ParagraphPanelState) {
            pp.align_left = false;
            pp.align_center = false;
            pp.align_right = false;
            pp.justify_left = false;
            pp.justify_center = false;
            pp.justify_right = false;
            pp.justify_all = false;
        }
        match key {
            "align_left"     => { if let Some(b) = v.as_bool() { if b { clear_aligns(self); self.align_left = true; } } }
            "align_center"   => { if let Some(b) = v.as_bool() { if b { clear_aligns(self); self.align_center = true; } } }
            "align_right"    => { if let Some(b) = v.as_bool() { if b { clear_aligns(self); self.align_right = true; } } }
            "justify_left"   => { if let Some(b) = v.as_bool() { if b { clear_aligns(self); self.justify_left = true; } } }
            "justify_center" => { if let Some(b) = v.as_bool() { if b { clear_aligns(self); self.justify_center = true; } } }
            "justify_right"  => { if let Some(b) = v.as_bool() { if b { clear_aligns(self); self.justify_right = true; } } }
            "justify_all"    => { if let Some(b) = v.as_bool() { if b { clear_aligns(self); self.justify_all = true; } } }
            "bullets" => {
                if let Some(s) = v.as_str() {
                    self.bullets = s.into();
                    if !s.is_empty() { self.numbered_list.clear(); }
                }
            }
            "numbered_list" => {
                if let Some(s) = v.as_str() {
                    self.numbered_list = s.into();
                    if !s.is_empty() { self.bullets.clear(); }
                }
            }
            "left_indent"         => { if let Some(n) = v.as_f64() { self.left_indent = n; } }
            "right_indent"        => { if let Some(n) = v.as_f64() { self.right_indent = n; } }
            "first_line_indent"   => { if let Some(n) = v.as_f64() { self.first_line_indent = n; } }
            "space_before"        => { if let Some(n) = v.as_f64() { self.space_before = n; } }
            "space_after"         => { if let Some(n) = v.as_f64() { self.space_after = n; } }
            "hyphenate"           => { if let Some(b) = v.as_bool() { self.hyphenate = b; } }
            "hanging_punctuation" => { if let Some(b) = v.as_bool() { self.hanging_punctuation = b; } }
            _ => {}
        }
    }

    /// The panel as the store holds it. Like Character and unlike Stroke there
    /// is **no flat global spelling to fall back to** — every Paragraph control
    /// binds `panel.<field>` only. A null or absent entry leaves the declared
    /// default, which for `align_left` is `true`.
    pub fn from_store(store: &crate::interpreter::state_store::StateStore) -> Self {
        let mut pp = Self::default();
        for f in FIELDS {
            let v = store.get_panel(PARAGRAPH_PANEL, f);
            if !v.is_null() {
                pp.set_field(f, v);
            }
        }
        pp
    }
}

/// Collapse the seven alignment radio bools to the
/// `(text-align, text-align-last)` pair per PARAGRAPH.md §Alignment.
/// `align_left` is the default and writes NOTHING, per the identity-value rule.
pub fn paragraph_align_attrs(pp: &ParagraphPanelState)
    -> (Option<String>, Option<String>) {
    if pp.align_center { (Some("center".into()), None) }
    else if pp.align_right { (Some("right".into()), None) }
    else if pp.justify_left { (Some("justify".into()), Some("left".into())) }
    else if pp.justify_center { (Some("justify".into()), Some("center".into())) }
    else if pp.justify_right { (Some("justify".into()), Some("right".into())) }
    else if pp.justify_all { (Some("justify".into()), Some("justify".into())) }
    else { (None, None) }  // align_left (default) → omit
}

/// Map the alignment radio bools to `text-anchor` for point text /
/// text-on-path per the §Alignment sub-mapping. Only the three non-justify
/// buttons map; the justify buttons fall through to the default `start`
/// (they are grayed for point text).
///
/// [`apply_to_selection`] writes it onto every selected POINT text's
/// `TextElem::text_anchor` (council 2026-10-01, O25); `None` writes `""`, the
/// identity value. Area text is left as it was: it aligns by the wrapper's
/// `text-align` and its anchor is inert ([`TextElem::anchor_shift`]). Text on
/// a path carries no anchor field. The shared vector is
/// `test_fixtures/paragraph_apply/text_anchor.json`.
pub fn paragraph_text_anchor(pp: &ParagraphPanelState) -> Option<String> {
    if pp.align_center { Some("middle".into()) }
    else if pp.align_right { Some("end".into()) }
    else { None }  // align_left → start (default; omit)
}

/// Inverse of [`paragraph_align_attrs`]: set the radio bool a
/// `(text_align, text_align_last)` pair denotes. Used when reading wrappers
/// back into the panel. Kept beside its inverse deliberately — the two are one
/// law, and a law split across a feature gate is the second-copy hazard this
/// whole node exists to avoid.
pub fn apply_align_radio(pp: &mut ParagraphPanelState, ta: &str, tal: &str) {
    pp.align_left = false;
    pp.align_center = false;
    pp.align_right = false;
    pp.justify_left = false;
    pp.justify_center = false;
    pp.justify_right = false;
    pp.justify_all = false;
    match (ta, tal) {
        ("center", _) => pp.align_center = true,
        ("right", _) => pp.align_right = true,
        ("justify", "left") => pp.justify_left = true,
        ("justify", "center") => pp.justify_center = true,
        ("justify", "right") => pp.justify_right = true,
        ("justify", "justify") => pp.justify_all = true,
        _ => pp.align_left = true,
    }
}

/// The paragraph attributes a wrapper tspan carries, cleared together.
/// Named once here so the demote arm below and the write arm cannot drift.
macro_rules! clear_paragraph_attrs {
    ($t:expr) => {{
        let t = $t;
        t.jas_role = None;
        t.text_align = None;
        t.text_align_last = None;
        t.text_indent = None;
        t.jas_left_indent = None;
        t.jas_right_indent = None;
        t.jas_space_before = None;
        t.jas_space_after = None;
        t.jas_hyphenate = None;
        t.jas_hanging_punctuation = None;
        t.jas_list_style = None;
        t.jas_word_spacing_min = None;
        t.jas_word_spacing_desired = None;
        t.jas_word_spacing_max = None;
        t.jas_letter_spacing_min = None;
        t.jas_letter_spacing_desired = None;
        t.jas_letter_spacing_max = None;
        t.jas_glyph_scaling_min = None;
        t.jas_glyph_scaling_desired = None;
        t.jas_glyph_scaling_max = None;
        t.jas_auto_leading = None;
        t.jas_single_word_justify = None;
        t.jas_hyphenate_min_word = None;
        t.jas_hyphenate_min_before = None;
        t.jas_hyphenate_min_after = None;
        t.jas_hyphenate_limit = None;
        t.jas_hyphenate_zone = None;
        t.jas_hyphenate_bias = None;
        t.jas_hyphenate_capitalized = None;
    }};
}

/// Find the paragraph wrapper tspan(s), repairing a corrupted one first, and
/// return their indices. The wrapper is the tspan whose `jas_role` is
/// `"paragraph"`; it carries the paragraph attributes and holds no content.
///
/// **Repair:** a wrapper with non-empty content is demoted to a body tspan
/// (keeping its content and per-character overrides, losing the role and the
/// paragraph attributes) and a fresh empty wrapper inheriting those attributes
/// is prepended in its place. **If no wrapper exists anywhere, an empty one is
/// prepended** and its index returned, so the apply always has a target.
pub fn ensure_paragraph_wrapper(tspans: &mut Vec<Tspan>) -> Vec<usize> {
    let bad: Vec<usize> = tspans.iter().enumerate()
        .filter_map(|(i, t)|
            if t.jas_role.as_deref() == Some("paragraph") && !t.content.is_empty() {
                Some(i)
            } else { None })
        .collect();
    // TSPAN.md invariants 6 and 7: a new tspan's id is strictly greater than
    // every id in the Text. The default tspan's id is 0, which the first body
    // tspan already holds, so each new wrapper takes `max + 1` instead.
    let fresh = |ts: &[Tspan]| ts.iter().map(|t| t.id).max().map_or(0, |m| m + 1);
    for &i in bad.iter().rev() {
        let id = fresh(tspans);
        let src = &tspans[i];
        let new_wrapper = Tspan {
            id,
            jas_role: Some("paragraph".into()),
            text_align: src.text_align.clone(),
            text_align_last: src.text_align_last.clone(),
            text_indent: src.text_indent,
            jas_left_indent: src.jas_left_indent,
            jas_right_indent: src.jas_right_indent,
            jas_space_before: src.jas_space_before,
            jas_space_after: src.jas_space_after,
            jas_hyphenate: src.jas_hyphenate,
            jas_hanging_punctuation: src.jas_hanging_punctuation,
            jas_list_style: src.jas_list_style.clone(),
            jas_word_spacing_min: src.jas_word_spacing_min,
            jas_word_spacing_desired: src.jas_word_spacing_desired,
            jas_word_spacing_max: src.jas_word_spacing_max,
            jas_letter_spacing_min: src.jas_letter_spacing_min,
            jas_letter_spacing_desired: src.jas_letter_spacing_desired,
            jas_letter_spacing_max: src.jas_letter_spacing_max,
            jas_glyph_scaling_min: src.jas_glyph_scaling_min,
            jas_glyph_scaling_desired: src.jas_glyph_scaling_desired,
            jas_glyph_scaling_max: src.jas_glyph_scaling_max,
            jas_auto_leading: src.jas_auto_leading,
            jas_single_word_justify: src.jas_single_word_justify.clone(),
            jas_hyphenate_min_word: src.jas_hyphenate_min_word,
            jas_hyphenate_min_before: src.jas_hyphenate_min_before,
            jas_hyphenate_min_after: src.jas_hyphenate_min_after,
            jas_hyphenate_limit: src.jas_hyphenate_limit,
            jas_hyphenate_zone: src.jas_hyphenate_zone,
            jas_hyphenate_bias: src.jas_hyphenate_bias,
            jas_hyphenate_capitalized: src.jas_hyphenate_capitalized,
            ..Tspan::default_tspan()
        };
        clear_paragraph_attrs!(&mut tspans[i]);
        tspans.insert(i, new_wrapper);
    }
    let existing: Vec<usize> = tspans.iter().enumerate()
        .filter_map(|(i, t)|
            if t.jas_role.as_deref() == Some("paragraph") { Some(i) } else { None })
        .collect();
    if !existing.is_empty() { return existing; }
    let wrapper = Tspan {
        id: fresh(tspans),
        jas_role: Some("paragraph".into()),
        ..Tspan::default_tspan()
    };
    tspans.insert(0, wrapper);
    vec![0]
}

/// **Push a full Paragraph panel state onto every Text / TextPath in the selection.**
/// Returns whether the document changed.
///
/// Whole-panel write used for Reset Panel (`reset_paragraph_panel`) and explicit
/// full-state writes; single-field user edits go through [`apply_field`] /
/// [`apply_field_value`] so untouched fields on a mixed selection are preserved.
/// Per the identity-value rule an attribute equal to its default is *omitted*
/// (written as `None`) rather than written, so a default panel clears the wrapper.
///
/// One `edit_document` for the whole selection, so a multi-element paragraph
/// change is ONE undo step (OP_LOG.md Increment 1).
pub fn apply_to_selection(
    model: &mut crate::document::model::Model, pp: &ParagraphPanelState,
) -> bool {
    use crate::geometry::element::Element;
    let (text_align, text_align_last) = paragraph_align_attrs(pp);
    let text_anchor = paragraph_text_anchor(pp).unwrap_or_default();
    let list_style = if !pp.bullets.is_empty() {
        Some(pp.bullets.clone())
    } else if !pp.numbered_list.is_empty() {
        Some(pp.numbered_list.clone())
    } else {
        None
    };
    let opt_f = |v: f64| if v == 0.0 { None } else { Some(v) };
    let opt_b = |v: bool| if !v { None } else { Some(true) };
    let left_indent = opt_f(pp.left_indent);
    let right_indent = opt_f(pp.right_indent);
    let first_line_indent = opt_f(pp.first_line_indent);
    let space_before = opt_f(pp.space_before);
    let space_after = opt_f(pp.space_after);
    let hyph = opt_b(pp.hyphenate);
    let hang_punct = opt_b(pp.hanging_punctuation);

    let mut doc = model.document().clone();
    let paths: Vec<Vec<usize>> = doc.selection.iter()
        .filter(|es| matches!(doc.get_element(&es.path),
                              Some(Element::Text(_)) | Some(Element::TextPath(_))))
        .map(|es| es.path.clone())
        .collect();
    let mut changed = false;
    for path in paths {
        let mut write = |tspans: &Vec<Tspan>| -> Vec<Tspan> {
            let mut tspans = tspans.clone();
            for i in ensure_paragraph_wrapper(&mut tspans) {
                let w = &mut tspans[i];
                w.text_align = text_align.clone();
                w.text_align_last = text_align_last.clone();
                w.text_indent = first_line_indent;
                w.jas_left_indent = left_indent;
                w.jas_right_indent = right_indent;
                w.jas_space_before = space_before;
                w.jas_space_after = space_after;
                w.jas_hyphenate = hyph;
                w.jas_hanging_punctuation = hang_punct;
                w.jas_list_style = list_style.clone();
            }
            tspans
        };
        let new_elem = match doc.get_element(&path) {
            Some(Element::Text(t)) => {
                let mut nt = t.clone();
                nt.tspans = write(&t.tspans);
                // POINT text's alignment is the anchor on the <text>, never the
                // wrapper (PARAGRAPH.md §Storage); area text's anchor is inert.
                if !nt.is_area_text() {
                    nt.text_anchor = text_anchor.clone();
                }
                Some(Element::Text(nt))
            }
            Some(Element::TextPath(tp)) => {
                let mut ntp = tp.clone();
                ntp.tspans = write(&tp.tspans);
                Some(Element::TextPath(ntp))
            }
            _ => None,
        };
        if let Some(e) = new_elem {
            doc = doc.replace_element(&path, e);
            changed = true;
        }
    }
    if changed {
        model.edit_document(doc);
    }
    changed
}

/// Every paragraph wrapper tspan of every selected Text / TextPath, in
/// selection order. The wrapper is the tspan whose `jas_role` is
/// `"paragraph"`; a selection may hold several.
pub fn selected_wrappers(doc: &crate::document::document::Document) -> Vec<Tspan> {
    use crate::geometry::element::Element;
    let mut out: Vec<Tspan> = Vec::new();
    for es in doc.selection.iter() {
        let tspans: Option<&[Tspan]> = match doc.get_element(&es.path) {
            Some(Element::Text(t)) => Some(&t.tspans[..]),
            Some(Element::TextPath(tp)) => Some(&tp.tspans[..]),
            _ => None,
        };
        if let Some(tspans) = tspans {
            out.extend(tspans.iter()
                       .filter(|ts| ts.jas_role.as_deref() == Some("paragraph"))
                       .cloned());
        }
    }
    out
}

/// Effective paragraph wrapper views for every selected Text / TextPath for
/// panel display: a text without a wrapper contributes a default wrapper, and
/// a point `Text` whose wrapper omits `text_align` (or has no wrapper) reflects
/// its `text_anchor` (`"middle"` -> `"center"`, `"end"` -> `"right"`).
pub fn effective_selected_wrappers(doc: &crate::document::document::Document) -> Vec<Tspan> {
    use crate::geometry::element::Element;
    let mut out: Vec<Tspan> = Vec::new();
    for es in doc.selection.iter() {
        match doc.get_element(&es.path) {
            Some(Element::Text(t)) => {
                let anchor_align: Option<String> = if !t.is_area_text() {
                    match t.text_anchor.as_str() {
                        "middle" => Some("center".into()),
                        "end" => Some("right".into()),
                        _ => None,
                    }
                } else {
                    None
                };
                let ws: Vec<Tspan> = t.tspans.iter()
                    .filter(|ts| ts.jas_role.as_deref() == Some("paragraph"))
                    .cloned()
                    .collect();
                if ws.is_empty() {
                    let mut w = Tspan::default_tspan();
                    w.jas_role = Some("paragraph".into());
                    w.text_align = anchor_align;
                    out.push(w);
                } else {
                    for mut w in ws {
                        if w.text_align.is_none() && anchor_align.is_some() {
                            w.text_align = anchor_align.clone();
                        }
                        out.push(w);
                    }
                }
            }
            Some(Element::TextPath(tp)) => {
                let ws: Vec<Tspan> = tp.tspans.iter()
                    .filter(|ts| ts.jas_role.as_deref() == Some("paragraph"))
                    .cloned()
                    .collect();
                if ws.is_empty() {
                    let mut w = Tspan::default_tspan();
                    w.jas_role = Some("paragraph".into());
                    out.push(w);
                } else {
                    out.extend(ws);
                }
            }
            _ => {}
        }
    }
    out
}

/// **Read the selection's wrappers back into panel state**, taking a value
/// only where EVERY wrapper agrees — a mixed selection leaves the field as it
/// was. (The panel SHOWS such a number as blank: [`shared_numbers`].)
///
/// ⛔ **THIS IS NOT DISPLAY-ONLY, AND IT IS THE ONE PLACE PARAGRAPH'S BOUNDARY
/// DIFFERS FROM CHARACTER'S.** The web app calls it immediately before every
/// paragraph write, and its own comment says why: *"Sync first so untouched
/// fields hold the selection's current values, not stale panel state, before
/// the new field is set and the whole panel is re-applied."* Because the apply
/// is WHOLE-PANEL, the pre-write sync is what stops an edit to one field from
/// stamping stale values over the other fifteen. The engine needs it for the
/// same reason, so it lives here and not beside `character_panel_post_write`.
pub fn sync_from_wrappers(pp: &mut ParagraphPanelState, wrappers: &[Tspan]) {
    if wrappers.is_empty() { return; }
    fn agree<T: PartialEq + Clone>(values: &[T]) -> Option<T> {
        let first = values.first()?.clone();
        if values.iter().all(|v| *v == first) { Some(first) } else { None }
    }
    let lefts: Vec<f64> = wrappers.iter().map(|w| w.jas_left_indent.unwrap_or(0.0)).collect();
    if let Some(v) = agree(&lefts) { pp.left_indent = v; }
    let rights: Vec<f64> = wrappers.iter().map(|w| w.jas_right_indent.unwrap_or(0.0)).collect();
    if let Some(v) = agree(&rights) { pp.right_indent = v; }
    let firsts: Vec<f64> = wrappers.iter().map(|w| w.text_indent.unwrap_or(0.0)).collect();
    if let Some(v) = agree(&firsts) { pp.first_line_indent = v; }
    let sb: Vec<f64> = wrappers.iter().map(|w| w.jas_space_before.unwrap_or(0.0)).collect();
    if let Some(v) = agree(&sb) { pp.space_before = v; }
    let sa: Vec<f64> = wrappers.iter().map(|w| w.jas_space_after.unwrap_or(0.0)).collect();
    if let Some(v) = agree(&sa) { pp.space_after = v; }
    let hy: Vec<bool> = wrappers.iter().map(|w| w.jas_hyphenate.unwrap_or(false)).collect();
    if let Some(v) = agree(&hy) { pp.hyphenate = v; }
    let hp: Vec<bool> = wrappers.iter()
        .map(|w| w.jas_hanging_punctuation.unwrap_or(false)).collect();
    if let Some(v) = agree(&hp) { pp.hanging_punctuation = v; }
    let styles: Vec<String> = wrappers.iter()
        .map(|w| w.jas_list_style.clone().unwrap_or_default()).collect();
    if let Some(ls) = agree(&styles) {
        if ls.starts_with("bullet-") { pp.bullets = ls; pp.numbered_list.clear(); }
        else if ls.starts_with("num-") { pp.numbered_list = ls; pp.bullets.clear(); }
        else { pp.bullets.clear(); pp.numbered_list.clear(); }
    }
    let tas: Vec<String> = wrappers.iter()
        .map(|w| w.text_align.clone().unwrap_or_else(|| "left".into())).collect();
    let tals: Vec<String> = wrappers.iter()
        .map(|w| w.text_align_last.clone().unwrap_or_default()).collect();
    if let (Some(ta), Some(tal)) = (agree(&tas), agree(&tals)) {
        apply_align_radio(pp, &ta, &tal);
    } else {
        pp.align_left = false;
        pp.align_center = false;
        pp.align_right = false;
        pp.justify_left = false;
        pp.justify_center = false;
        pp.justify_right = false;
        pp.justify_all = false;
    }
}

/// The five number fields as `wrappers` hold them: the one value on which every
/// paragraph agrees, or `None`, which the panel shows as a BLANK field
/// (PARAGRAPH.md §Selection model rule 2). For display alone: a
/// [`ParagraphPanelState`] holds a number in every field and cannot say "blank".
pub fn shared_numbers(wrappers: &[Tspan]) -> [(&'static str, Option<f64>); 5] {
    let shared = |read: fn(&Tspan) -> Option<f64>| {
        let mut values = wrappers.iter().map(|w| read(w).unwrap_or(0.0));
        let first = values.next()?;
        values.all(|v| v == first).then_some(first)
    };
    [
        ("left_indent", shared(|w| w.jas_left_indent)),
        ("right_indent", shared(|w| w.jas_right_indent)),
        ("first_line_indent", shared(|w| w.text_indent)),
        ("space_before", shared(|w| w.jas_space_before)),
        ("space_after", shared(|w| w.jas_space_after)),
    ]
}

/// Hyphenate as `wrappers` hold it, or `None` where they differ: the panel's box
/// shows a dash then (WIDGET_EVENTS.md, `checkbox`). For display alone, as
/// [`shared_numbers`] is.
pub fn shared_hyphenate(wrappers: &[Tspan]) -> Option<bool> {
    let mut values = wrappers.iter().map(|w| w.jas_hyphenate.unwrap_or(false));
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

/// The panel as the DOCUMENT says it is (display read).
pub fn panel_from_document(doc: &crate::document::document::Document)
    -> ParagraphPanelState {
    let mut pp = ParagraphPanelState::default();
    sync_from_wrappers(&mut pp, &effective_selected_wrappers(doc));
    pp
}

/// The Justification and Hyphenation dialogs' fields as the SELECTED
/// paragraphs hold them (PARAGRAPH.md §Justification Dialog, "Mixed
/// selection"; the Hyphenation dialog stores on the same wrappers): a field is
/// the value every selected paragraph wrapper agrees on, or null when they
/// differ. An ABSENT attribute is its dialog's declared default, read from
/// that dialog's own `state:`, so a dialog and this view cannot disagree on
/// it. With no paragraph selected every field is its default. Both dialogs'
/// `init:` read this as `active_document.paragraph_wrappers`.
pub fn paragraph_dialog_values(doc: &crate::document::document::Document)
    -> serde_json::Map<String, serde_json::Value> {
    use serde_json::{json, Value};
    let ws = crate::interpreter::workspace::Workspace::load();
    let state_of = |id: &str| ws.as_ref().and_then(|w| w.dialog(id).cloned())
        .map(|d| d["state"].clone()).unwrap_or(Value::Null);
    let (justification, hyphenation) = (state_of("paragraph_justification"), state_of("paragraph_hyphenation"));
    let fields: [(&str, bool, fn(&Tspan) -> Option<Value>); 19] = [
        ("word_spacing_min", false, |t| t.jas_word_spacing_min.map(|x| json!(x))),
        ("word_spacing_desired", false, |t| t.jas_word_spacing_desired.map(|x| json!(x))),
        ("word_spacing_max", false, |t| t.jas_word_spacing_max.map(|x| json!(x))),
        ("letter_spacing_min", false, |t| t.jas_letter_spacing_min.map(|x| json!(x))),
        ("letter_spacing_desired", false, |t| t.jas_letter_spacing_desired.map(|x| json!(x))),
        ("letter_spacing_max", false, |t| t.jas_letter_spacing_max.map(|x| json!(x))),
        ("glyph_scaling_min", false, |t| t.jas_glyph_scaling_min.map(|x| json!(x))),
        ("glyph_scaling_desired", false, |t| t.jas_glyph_scaling_desired.map(|x| json!(x))),
        ("glyph_scaling_max", false, |t| t.jas_glyph_scaling_max.map(|x| json!(x))),
        ("auto_leading", false, |t| t.jas_auto_leading.map(|x| json!(x))),
        ("single_word_justify", false, |t| t.jas_single_word_justify.clone().map(Value::String)),
        ("hyphenate", true, |t| t.jas_hyphenate.map(Value::Bool)),
        ("hyphenate_min_word", true, |t| t.jas_hyphenate_min_word.map(|x| json!(x))),
        ("hyphenate_min_before", true, |t| t.jas_hyphenate_min_before.map(|x| json!(x))),
        ("hyphenate_min_after", true, |t| t.jas_hyphenate_min_after.map(|x| json!(x))),
        ("hyphenate_limit", true, |t| t.jas_hyphenate_limit.map(|x| json!(x))),
        ("hyphenate_zone", true, |t| t.jas_hyphenate_zone.map(|x| json!(x))),
        ("hyphenate_bias", true, |t| t.jas_hyphenate_bias.map(|x| json!(x))),
        ("hyphenate_capitalized", true, |t| t.jas_hyphenate_capitalized.map(Value::Bool)),
    ];
    let wrappers = selected_wrappers(doc);
    let mut m = serde_json::Map::new();
    for (key, in_hyphenation, read) in fields {
        let defaults = if in_hyphenation { &hyphenation } else { &justification };
        let default = defaults[key]["default"].clone();
        let mut values = wrappers.iter().map(|w| read(w).unwrap_or_else(|| default.clone()));
        let first = values.next();
        let shared = match first {
            None => default.clone(),
            Some(v) => if values.all(|o| json_same(&o, &v)) { v } else { Value::Null },
        };
        m.insert(key.to_string(), shared);
    }
    m
}

/// Two JSON values as one: numbers by value (`45` is `45.0`), the rest exactly.
fn json_same(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-9,
        _ => a == b,
    }
}

/// **The sixteen fields as the SELECTION holds them**, for the engine's panel
/// scope — the role `properties_host::live_values` plays for Properties.
///
/// ⛔ **WITHOUT THIS, THE PANEL'S SCOPE IS WHATEVER THE STORE LAST HAPPENED TO
/// HOLD, AND A BOOLEAN WIDGET READS IT TO DECIDE WHAT A PRESS MEANS.** The
/// seven alignment controls are checkboxes bound to `panel.align_*`, and a
/// press writes the NEGATION of the bound expression. `bind_write` writes the
/// one bool pressed and never clears its siblings, so a store-backed scope
/// still reads `align_left = true` after the user has moved to centre — and
/// the next press on Left evaluates `not true`, writes FALSE, and selects
/// nothing. Derived from the document the same press evaluates `not false`
/// and selects Left, which is what the web app achieves by syncing first.
pub fn live_values(doc: &crate::document::document::Document)
    -> serde_json::Map<String, serde_json::Value> {
    use serde_json::json;
    let pp = panel_from_document(doc);
    let mut m = serde_json::Map::new();
    m.insert("align_left".into(), json!(pp.align_left));
    m.insert("align_center".into(), json!(pp.align_center));
    m.insert("align_right".into(), json!(pp.align_right));
    m.insert("justify_left".into(), json!(pp.justify_left));
    m.insert("justify_center".into(), json!(pp.justify_center));
    m.insert("justify_right".into(), json!(pp.justify_right));
    m.insert("justify_all".into(), json!(pp.justify_all));
    m.insert("bullets".into(), json!(pp.bullets));
    m.insert("numbered_list".into(), json!(pp.numbered_list));
    m.insert("left_indent".into(), json!(pp.left_indent));
    m.insert("right_indent".into(), json!(pp.right_indent));
    m.insert("first_line_indent".into(), json!(pp.first_line_indent));
    m.insert("space_before".into(), json!(pp.space_before));
    m.insert("space_after".into(), json!(pp.space_after));
    let wrappers = effective_selected_wrappers(doc);
    if !wrappers.is_empty() {
        for (field, shared) in shared_numbers(&wrappers) {
            m.insert(field.into(), json!(shared));
        }
    }
    m.insert("hyphenate".into(), if wrappers.is_empty() { json!(pp.hyphenate) } else { json!(shared_hyphenate(&wrappers)) });
    m.insert("hanging_punctuation".into(), json!(pp.hanging_punctuation));
    debug_assert_eq!(m.len(), FIELDS.len(),
                     "live_values must expose every field the panel declares");
    // The two DERIVED PREDICATES. They reach no attribute — `is_field_key`
    // answers false for both — but they drive every control's `disabled:`
    // binding, and the panel's own YAML states the obligation: *"Native apps
    // overwrite on selection change; flask demo keeps the default."* Both
    // default to TRUE, so an engine that does not overwrite them reports every
    // control enabled on an empty selection. Swift computes them in
    // `paragraphPanelLiveOverrides`; this is the same law.
    let (any_text, all_area) = text_selection_facts(doc);
    m.insert("text_selected".into(), json!(any_text));
    m.insert("area_text_selected".into(), json!(any_text && all_area));
    m
}

/// `(any text selected, every selected text element is AREA text)`.
///
/// Area text is a wrapping frame — `width > 0 && height > 0`. A TextPath is
/// never area text, which is why it clears `all_area` while still counting as
/// text: the JUSTIFY_* controls, the indents and hyphenation are area-only.
fn text_selection_facts(doc: &crate::document::document::Document) -> (bool, bool) {
    use crate::geometry::element::Element;
    let mut any_text = false;
    let mut all_area = true;
    for es in doc.selection.iter() {
        match doc.get_element(&es.path) {
            Some(Element::Text(t)) => {
                any_text = true;
                if !(t.width > 0.0 && t.height > 0.0) { all_area = false; }
            }
            Some(Element::TextPath(_)) => {
                any_text = true;
                all_area = false;
            }
            _ => {}
        }
    }
    (any_text, all_area)
}

/// Write ONLY the attribute(s) owned by Paragraph-panel `key` with `value`
/// onto every selected `Text` / `TextPath`, preserving every other attribute on
/// each element (`transcripts/PARAGRAPH.md` Selection model rule 5).
pub fn apply_field_value(
    model: &mut crate::document::model::Model,
    key: &str,
    value: &serde_json::Value,
) -> bool {
    use crate::geometry::element::Element;
    if !is_field_key(key) {
        return false;
    }

    enum FieldWrite {
        Align {
            text_align: Option<String>,
            text_align_last: Option<String>,
            text_anchor: String,
        },
        ListStyle(Option<String>),
        LeftIndent(Option<f64>),
        RightIndent(Option<f64>),
        FirstLineIndent(Option<f64>),
        SpaceBefore(Option<f64>),
        SpaceAfter(Option<f64>),
        Hyphenate(Option<bool>),
        HangingPunctuation(Option<bool>),
    }

    let opt_f = |v: f64| if v == 0.0 { None } else { Some(v) };
    let opt_b = |v: bool| if !v { None } else { Some(true) };

    let write_kind = match key {
        "align_left" | "align_center" | "align_right"
        | "justify_left" | "justify_center" | "justify_right" | "justify_all" => {
            if value.as_bool() != Some(true) {
                return false;
            }
            let mut pp = ParagraphPanelState::default();
            pp.set_field(key, value);
            let (text_align, text_align_last) = paragraph_align_attrs(&pp);
            let text_anchor = paragraph_text_anchor(&pp).unwrap_or_default();
            FieldWrite::Align { text_align, text_align_last, text_anchor }
        }
        "bullets" | "numbered_list" => {
            let Some(s) = value.as_str() else { return false; };
            FieldWrite::ListStyle(if s.is_empty() { None } else { Some(s.to_string()) })
        }
        "left_indent" => {
            let Some(n) = value.as_f64() else { return false; };
            FieldWrite::LeftIndent(opt_f(n))
        }
        "right_indent" => {
            let Some(n) = value.as_f64() else { return false; };
            FieldWrite::RightIndent(opt_f(n))
        }
        "first_line_indent" => {
            let Some(n) = value.as_f64() else { return false; };
            FieldWrite::FirstLineIndent(opt_f(n))
        }
        "space_before" => {
            let Some(n) = value.as_f64() else { return false; };
            FieldWrite::SpaceBefore(opt_f(n))
        }
        "space_after" => {
            let Some(n) = value.as_f64() else { return false; };
            FieldWrite::SpaceAfter(opt_f(n))
        }
        "hyphenate" => {
            let Some(b) = value.as_bool() else { return false; };
            FieldWrite::Hyphenate(opt_b(b))
        }
        "hanging_punctuation" => {
            let Some(b) = value.as_bool() else { return false; };
            FieldWrite::HangingPunctuation(opt_b(b))
        }
        _ => return false,
    };

    let mut doc = model.document().clone();
    let paths: Vec<Vec<usize>> = doc.selection.iter()
        .filter(|es| matches!(doc.get_element(&es.path),
                              Some(Element::Text(_)) | Some(Element::TextPath(_))))
        .map(|es| es.path.clone())
        .collect();
    let mut changed = false;
    for path in paths {
        let apply_tspans = |tspans: &Vec<Tspan>| -> Vec<Tspan> {
            let mut tspans = tspans.clone();
            for i in ensure_paragraph_wrapper(&mut tspans) {
                let w = &mut tspans[i];
                match &write_kind {
                    FieldWrite::Align { text_align, text_align_last, .. } => {
                        w.text_align = text_align.clone();
                        w.text_align_last = text_align_last.clone();
                    }
                    FieldWrite::ListStyle(ls) => w.jas_list_style = ls.clone(),
                    FieldWrite::LeftIndent(v) => w.jas_left_indent = *v,
                    FieldWrite::RightIndent(v) => w.jas_right_indent = *v,
                    FieldWrite::FirstLineIndent(v) => w.text_indent = *v,
                    FieldWrite::SpaceBefore(v) => w.jas_space_before = *v,
                    FieldWrite::SpaceAfter(v) => w.jas_space_after = *v,
                    FieldWrite::Hyphenate(v) => w.jas_hyphenate = *v,
                    FieldWrite::HangingPunctuation(v) => w.jas_hanging_punctuation = *v,
                }
            }
            tspans
        };
        let new_elem = match doc.get_element(&path) {
            Some(Element::Text(t)) => {
                let mut nt = t.clone();
                nt.tspans = apply_tspans(&t.tspans);
                if let FieldWrite::Align { ref text_anchor, .. } = write_kind {
                    if !nt.is_area_text() {
                        nt.text_anchor = text_anchor.clone();
                    }
                }
                Some(Element::Text(nt))
            }
            Some(Element::TextPath(tp)) => {
                let mut ntp = tp.clone();
                ntp.tspans = apply_tspans(&tp.tspans);
                Some(Element::TextPath(ntp))
            }
            _ => None,
        };
        if let Some(e) = new_elem {
            doc = doc.replace_element(&path, e);
            changed = true;
        }
    }
    if changed {
        model.edit_document(doc);
    }
    changed
}

/// **The engine's entry point: apply a write to `key`.** Writes ONLY the
/// attribute(s) owned by `key`, preserving every other attribute on each
/// selected text element. Derived predicates (`text_selected`,
/// `area_text_selected`) are refused.
pub fn apply_field(
    model: &mut crate::document::model::Model,
    store: &crate::interpreter::state_store::StateStore,
    key: &str,
) -> bool {
    let raw = store.get_panel(PARAGRAPH_PANEL, key);
    if !raw.is_null() {
        return apply_field_value(model, key, raw);
    }
    let default_val = match key {
        "align_left" => serde_json::json!(true),
        "align_center" | "align_right"
        | "justify_left" | "justify_center" | "justify_right" | "justify_all"
        | "hyphenate" | "hanging_punctuation" => serde_json::json!(false),
        "bullets" | "numbered_list" => serde_json::json!(""),
        "left_indent" | "right_indent" | "first_line_indent"
        | "space_before" | "space_after" => serde_json::json!(0.0),
        _ => return false,
    };
    apply_field_value(model, key, &default_val)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⛔ **EVERY ARM IN THIS MODULE RUNS IN A BUILD WITH NO WEB FEATURE, AND
    /// THAT IS THE WHOLE POINT OF W2b-7.** Before this move the paragraph law
    /// lived inside `#[cfg(feature = "web")] app_state`, so not one of these
    /// tests could be written — the types they name did not exist in a
    /// web-free build. They are the reachability receipt, not extra coverage.
    ///
    /// ⚠️ **THE COMMAND MATTERS AND THE OBVIOUS ONE IS WRONG.** This crate
    /// declares `default = ["web"]`, so `cargo test --lib` *and*
    /// `cargo test --lib --features ffi` both build WITH web and would pass
    /// these arms with the gate still in place. The web-free set is
    /// `cargo test --lib --no-default-features --features ffi`, which is what
    /// CI runs.
    ///
    /// Every `panel.<key>` the Paragraph panel's YAML declares, read from the
    /// artifact — a key list typed into a test is a claim about the panel that
    /// nothing re-checks when the panel changes.
    fn declared_panel_keys() -> Vec<String> {
        let src = std::fs::read_to_string(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../workspace/panels/paragraph.yaml"))
            .expect("paragraph.yaml is readable");
        let mut out: Vec<String> = Vec::new();
        let mut rest = src.as_str();
        while let Some(i) = rest.find("panel.") {
            rest = &rest[i + 6..];
            let k: String = rest.chars()
                .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_')
                .collect();
            if !k.is_empty() && !out.contains(&k) {
                out.push(k);
            }
        }
        assert!(out.len() > 12, "read only {} keys — the YAML's shape changed", out.len());
        out
    }

    /// **THE KEY TABLE, PARTITIONED AGAINST THE PANEL'S OWN YAML.** The panel
    /// declares N keys; each either reaches the document or is a derived
    /// read-only predicate, and the split must be exactly sixteen against the
    /// two. Drift in EITHER direction reds.
    ///
    /// ⚠️ **SIXTEEN, NOT THE FIFTEEN THE PANEL HAS BODY INPUTS FOR.** The
    /// sixteenth, `hanging_punctuation`, is reachable only through the panel
    /// MENU (`action: toggle_hanging_punctuation`). A key list derived from
    /// body widgets reads 15 and would agree with a host that had dropped it —
    /// which is why this partitions `panel.<key>` occurrences, a population
    /// that includes the menu's `checked:` binding.
    #[test]
    fn the_yaml_keys_partition_into_sixteen_fields_and_two_predicates() {
        let declared = declared_panel_keys();
        let (owns, derived): (Vec<&String>, Vec<&String>) =
            declared.iter().partition(|k| is_field_key(k));
        assert_eq!(owns.len(), 16,
                   "the panel declares {} document-writing keys, not 16: {:?}",
                   owns.len(), owns);
        let mut preds: Vec<&str> = derived.iter().map(|s| s.as_str()).collect();
        preds.sort_unstable();
        assert_eq!(preds, ["area_text_selected", "text_selected"],
                   "a declared key reaches no attribute and is not one of the \
                    two derived predicates");
        // Anti-vacuity: the partition covers the WHOLE declared set, so
        // neither side can be right by being empty.
        assert_eq!(owns.len() + preds.len(), declared.len());
    }

    /// The two derived predicates drive `disabled:` bindings and own no
    /// attribute; a write to one must not push an undo step that changes
    /// nothing.
    #[test]
    fn derived_predicates_are_not_field_keys() {
        for k in ["text_selected", "area_text_selected", "not_a_field", ""] {
            assert!(!is_field_key(k), "{k}");
        }
        // Anti-vacuity: the same predicate says YES to a real field, so the
        // four NOs above are a reading and not a function that always refuses.
        assert!(is_field_key("align_left"));
        assert!(is_field_key("hanging_punctuation"));
    }

    fn with_align(which: &str) -> ParagraphPanelState {
        let mut pp = ParagraphPanelState::default();
        pp.set_field(which, &serde_json::json!(true));
        pp
    }

    const ALIGN_KEYS: [&str; 7] = [
        "align_left", "align_center", "align_right",
        "justify_left", "justify_center", "justify_right", "justify_all",
    ];

    /// **THE SEVEN ALIGNMENT STATES MUST READ PAIRWISE DISTINCT, AND EVERY
    /// PAIR IS ASSERTED.** A table's power is in its probes, not its row count:
    /// two rows collapsing to the same `(text-align, text-align-last)` pair
    /// would make the mapping untested for both, and the rows being
    /// semantically distinct is not evidence that their readings are.
    #[test]
    fn the_seven_alignment_states_read_pairwise_distinct() {
        let pairs: Vec<(Option<String>, Option<String>)> =
            ALIGN_KEYS.iter().map(|k| paragraph_align_attrs(&with_align(k))).collect();
        assert_eq!(pairs.len(), 7);
        for i in 0..pairs.len() {
            for j in (i + 1)..pairs.len() {
                assert_ne!(pairs[i], pairs[j],
                           "{} and {} both read {:?} — the mapping is untested \
                            for both", ALIGN_KEYS[i], ALIGN_KEYS[j], pairs[i]);
            }
        }
        // align_left is the default and writes NOTHING (identity-value rule).
        assert_eq!(pairs[0], (None, None), "align_left must omit both attributes");
    }

    /// `apply_align_radio` is the inverse of `paragraph_align_attrs`, and a
    /// round trip through the attribute pair must return the same state. The
    /// two are one law; this is what keeps them from drifting apart.
    #[test]
    fn every_alignment_state_round_trips_through_its_attributes() {
        for k in ALIGN_KEYS {
            let pp = with_align(k);
            let (ta, tal) = paragraph_align_attrs(&pp);
            let mut back = ParagraphPanelState::default();
            apply_align_radio(&mut back,
                              ta.as_deref().unwrap_or(""),
                              tal.as_deref().unwrap_or(""));
            assert_eq!(flags_of(&back), flags_of(&pp),
                       "{k} did not survive a round trip through {:?}/{:?}", ta, tal);
        }
    }

    fn flags_of(pp: &ParagraphPanelState) -> [bool; 7] {
        [pp.align_left, pp.align_center, pp.align_right,
         pp.justify_left, pp.justify_center, pp.justify_right, pp.justify_all]
    }

    /// The radio law: setting one alignment true clears the other six, so
    /// exactly one is ever set.
    #[test]
    fn setting_an_alignment_clears_the_other_six() {
        for k in ALIGN_KEYS {
            let pp = with_align(k);
            assert_eq!(flags_of(&pp).iter().filter(|b| **b).count(), 1,
                       "{k} left {:?}", flags_of(&pp));
        }
    }

    /// Bullets and numbered-list both spell the single `jas_list_style`
    /// attribute, so a non-empty write to one clears the other.
    #[test]
    fn bullets_and_numbered_list_are_mutually_exclusive() {
        let mut pp = ParagraphPanelState::default();
        pp.set_field("bullets", &serde_json::json!("disc"));
        assert_eq!(pp.bullets, "disc");
        pp.set_field("numbered_list", &serde_json::json!("decimal"));
        assert_eq!(pp.numbered_list, "decimal");
        assert_eq!(pp.bullets, "", "a numbered list must clear the bullets");
        pp.set_field("bullets", &serde_json::json!("circle"));
        assert_eq!(pp.numbered_list, "", "bullets must clear the numbered list");
    }

    /// ⚠️ **THE EMPTY STRING IS "no marker", NOT "clear the other one".**
    /// Clearing on empty would make deselecting bullets silently deselect a
    /// numbered list too.
    #[test]
    fn an_empty_list_string_does_not_clear_the_other() {
        let mut pp = ParagraphPanelState::default();
        pp.set_field("numbered_list", &serde_json::json!("decimal"));
        pp.set_field("bullets", &serde_json::json!(""));
        assert_eq!(pp.numbered_list, "decimal",
                   "an empty bullets write cleared the numbered list");
    }

    /// A value of the wrong JSON type leaves the field alone, as the web
    /// renderer's setter did.
    #[test]
    fn a_wrong_typed_value_leaves_the_field_alone() {
        let mut pp = ParagraphPanelState::default();
        pp.set_field("left_indent", &serde_json::json!("not a number"));
        assert_eq!(pp.left_indent, 0.0);
        pp.set_field("hyphenate", &serde_json::json!(12));
        assert!(!pp.hyphenate);
        pp.set_field("bullets", &serde_json::json!(true));
        assert_eq!(pp.bullets, "");
    }

    /// A null or absent store entry leaves the declared default — and the
    /// default that matters is `align_left = true`, because it is the one
    /// state that writes no attribute at all.
    #[test]
    fn from_store_on_an_empty_store_is_the_declared_default() {
        let store = crate::interpreter::state_store::StateStore::new();
        let pp = ParagraphPanelState::from_store(&store);
        assert!(pp.align_left, "the default alignment was lost");
        assert_eq!(flags_of(&pp).iter().filter(|b| **b).count(), 1);
        assert_eq!(paragraph_align_attrs(&pp), (None, None));
    }

    fn body(content: &str) -> Tspan {
        Tspan { content: content.into(), ..Tspan::default_tspan() }
    }

    fn wrapper() -> Tspan {
        Tspan { jas_role: Some("paragraph".into()), ..Tspan::default_tspan() }
    }

    /// With no wrapper anywhere, one is prepended so the apply always has a
    /// target — and it is prepended, not appended, because the wrapper carries
    /// the paragraph attributes for the content that follows it.
    #[test]
    fn a_wrapper_is_prepended_when_none_exists() {
        let mut tspans = vec![body("hello"), body("world")];
        let idx = ensure_paragraph_wrapper(&mut tspans);
        assert_eq!(idx, vec![0]);
        assert_eq!(tspans.len(), 3);
        assert_eq!(tspans[0].jas_role.as_deref(), Some("paragraph"));
        assert!(tspans[0].content.is_empty(), "the wrapper must hold no content");
        assert_eq!(tspans[1].content, "hello", "the body tspans must survive in order");
        assert_eq!(tspans[2].content, "world");
    }

    /// **THE REPAIR ARM.** A wrapper carrying content is corrupt: it is demoted
    /// to a body tspan and a fresh empty wrapper INHERITING its paragraph
    /// attributes takes its place. The content must survive and the attributes
    /// must move — asserting only one of those passes if the other is dropped.
    #[test]
    fn a_wrapper_with_content_is_demoted_and_its_attributes_are_inherited() {
        let mut bad = wrapper();
        bad.content = "trapped".into();
        bad.text_align = Some("center".into());
        bad.jas_left_indent = Some(12.0);
        let mut tspans = vec![bad];

        let idx = ensure_paragraph_wrapper(&mut tspans);

        assert_eq!(idx, vec![0], "the fresh wrapper is the target");
        assert_eq!(tspans.len(), 2);
        // The new wrapper inherited the paragraph attributes...
        assert_eq!(tspans[0].jas_role.as_deref(), Some("paragraph"));
        assert_eq!(tspans[0].text_align.as_deref(), Some("center"));
        assert_eq!(tspans[0].jas_left_indent, Some(12.0));
        assert!(tspans[0].content.is_empty());
        // ...and the demoted tspan kept its CONTENT and lost the role and the
        // attributes, so the pair cannot both claim to be the wrapper.
        assert_eq!(tspans[1].content, "trapped", "the content was lost");
        assert_eq!(tspans[1].jas_role, None, "the demoted tspan is still a wrapper");
        assert_eq!(tspans[1].text_align, None, "the demoted tspan kept an attribute");
        assert_eq!(tspans[1].jas_left_indent, None);
    }

    /// **A NEW WRAPPER TAKES A FRESH ID** (TSPAN.md invariants 6 and 7: ids are
    /// unique within a Text, and a new id is strictly greater than every id in
    /// it). The default tspan's id is 0, which the first body tspan already has,
    /// so a wrapper built from it repeated the id. Ids are asserted pairwise
    /// distinct and the new one above the old maximum, on bodies whose ids are
    /// not 0..n, so a wrapper that copied any one body's id fails too.
    #[test]
    fn a_new_wrapper_takes_a_fresh_id_on_both_insert_paths() {
        let with_id = |mut t: Tspan, id| { t.id = id; t };
        // The prepend path.
        let mut tspans = vec![with_id(body("hello"), 0), with_id(body("world"), 7)];
        ensure_paragraph_wrapper(&mut tspans);
        assert_eq!(tspans[0].id, 8, "the prepended wrapper's id is max + 1");
        // The repair path: the demoted tspan keeps its id, the wrapper is fresh.
        let mut bad = wrapper();
        bad.content = "trapped".into();
        let mut tspans = vec![with_id(bad, 3), with_id(body("tail"), 5)];
        ensure_paragraph_wrapper(&mut tspans);
        assert_eq!(tspans.iter().map(|t| t.id).collect::<Vec<_>>(), vec![6, 3, 5],
            "the demoted tspan keeps its id and the new wrapper takes max + 1");
        // Two corrupt wrappers: each new wrapper is fresh against the other.
        let (mut a, mut b) = (wrapper(), wrapper());
        a.content = "a".into();
        b.content = "b".into();
        let mut tspans = vec![with_id(a, 0), with_id(b, 1)];
        ensure_paragraph_wrapper(&mut tspans);
        let mut ids: Vec<_> = tspans.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), tspans.len(), "ids repeat: {:?}", tspans.iter().map(|t| t.id).collect::<Vec<_>>());
    }

    /// An existing empty wrapper is used as-is — no repair, no second wrapper.
    #[test]
    fn an_existing_empty_wrapper_is_reused() {
        let mut tspans = vec![wrapper(), body("hello")];
        let idx = ensure_paragraph_wrapper(&mut tspans);
        assert_eq!(idx, vec![0]);
        assert_eq!(tspans.len(), 2, "a second wrapper was inserted");
    }

    // ---- the document write, in a build with no web feature ----------------

    fn text_doc() -> crate::document::document::Document {
        use crate::geometry::element::{CommonProps, Element, TextElem};
        use crate::document::document::{Document, ElementSelection};
        let elem = Element::Text(TextElem::from_string(
            0.0, 16.0, "hello", "sans-serif", 16.0, "normal", "normal", "none",
            0.0, 0.0, None, None, CommonProps::default()));
        let mut doc = Document::default();
        doc.layers = vec![elem];
        doc.selection = vec![ElementSelection::all(vec![0])];
        doc
    }

    fn wrapper_of(model: &crate::document::model::Model) -> Tspan {
        use crate::geometry::element::Element;
        let doc = model.document();
        match doc.get_element(&vec![0]) {
            Some(Element::Text(t)) => t.tspans.iter()
                .find(|s| s.jas_role.as_deref() == Some("paragraph"))
                .expect("no paragraph wrapper on the element").clone(),
            other => panic!("expected a Text element, got {:?}", other.map(|_| "other")),
        }
    }

    /// **THE REACHABILITY ARM: the engine's own route writes the document, in
    /// a build with no web feature.** Until this move the paragraph apply was
    /// behind `feature = "web"` and this could not be written at all.
    #[test]
    fn apply_to_selection_writes_the_wrapper_web_free() {
        let mut model = crate::document::model::Model::new(text_doc(), None);
        let mut pp = ParagraphPanelState::default();
        pp.set_field("align_center", &serde_json::json!(true));
        pp.set_field("left_indent", &serde_json::json!(12.0));
        pp.set_field("hyphenate", &serde_json::json!(true));

        assert!(apply_to_selection(&mut model, &pp), "the apply reported no change");

        let w = wrapper_of(&model);
        assert_eq!(w.text_align.as_deref(), Some("center"));
        assert_eq!(w.jas_left_indent, Some(12.0));
        assert_eq!(w.jas_hyphenate, Some(true));
    }

    /// **THE IDENTITY-VALUE RULE: a field at its default is OMITTED, not
    /// written.** This is what makes a default panel clear the wrapper rather
    /// than stamp zeros onto it, and it is the half a "did it write?" arm
    /// cannot see.
    #[test]
    fn a_default_panel_omits_every_attribute() {
        let mut model = crate::document::model::Model::new(text_doc(), None);
        // First put values on, so the omission below is a READING and not the
        // trivial truth that nothing was ever there.
        let mut pp = ParagraphPanelState::default();
        pp.set_field("align_right", &serde_json::json!(true));
        pp.set_field("left_indent", &serde_json::json!(12.0));
        pp.set_field("space_before", &serde_json::json!(4.0));
        pp.set_field("hyphenate", &serde_json::json!(true));
        pp.set_field("bullets", &serde_json::json!("disc"));
        apply_to_selection(&mut model, &pp);
        let before = wrapper_of(&model);
        assert_eq!(before.text_align.as_deref(), Some("right"));
        assert_eq!(before.jas_left_indent, Some(12.0));
        assert_eq!(before.jas_list_style.as_deref(), Some("disc"));

        // Now the default panel, which must clear all of it.
        apply_to_selection(&mut model, &ParagraphPanelState::default());
        let w = wrapper_of(&model);
        assert_eq!(w.text_align, None, "align_left must omit text-align");
        assert_eq!(w.text_align_last, None);
        assert_eq!(w.jas_left_indent, None, "a zero indent must be omitted");
        assert_eq!(w.jas_right_indent, None);
        assert_eq!(w.text_indent, None);
        assert_eq!(w.jas_space_before, None);
        assert_eq!(w.jas_space_after, None);
        assert_eq!(w.jas_hyphenate, None, "a false flag must be omitted, not written false");
        assert_eq!(w.jas_hanging_punctuation, None);
        assert_eq!(w.jas_list_style, None);
    }

    /// **THE UNANIMITY LAW: A MIXED SELECTION LEAVES THE FIELD ALONE.**
    /// `sync_from_wrappers` takes a value only where EVERY wrapper agrees —
    /// that is how a panel shows "no single value", and it is what stops a
    /// multi-paragraph selection from silently adopting whichever paragraph
    /// happened to be first and then writing it over all of them.
    ///
    /// ⭐ Written because a mutant SURVIVED: making `agree` return the first
    /// value instead of requiring unanimity passed every arm I had. Each arm
    /// used a single wrapper, so none could tell the two apart.
    #[test]
    fn a_mixed_selection_leaves_the_disagreeing_field_alone() {
        let mut a = wrapper();
        a.jas_left_indent = Some(10.0);
        a.text_align = Some("center".into());
        let mut b = wrapper();
        b.jas_left_indent = Some(99.0);       // disagrees
        b.text_align = Some("center".into()); // agrees

        let mut pp = ParagraphPanelState::default();
        pp.left_indent = 7.0;   // a sentinel the sync must not overwrite
        sync_from_wrappers(&mut pp, &[a.clone(), b.clone()]);

        assert_eq!(pp.left_indent, 7.0,
                   "a disagreeing field took a value ({}) instead of being left \
                    alone — `agree` is not requiring unanimity", pp.left_indent);
        // Anti-vacuity: the field they DO agree on was taken, so the sync ran
        // and the assertion above is a reading rather than a dead call.
        assert!(pp.align_center, "the agreed field was not taken, so the sync \
                                  did not run and the first assert proves nothing");

        // And with the disagreement removed, the same field IS taken — so the
        // refusal above is about disagreement and not about that field.
        let mut c = b.clone();
        c.jas_left_indent = Some(10.0);
        let mut pp2 = ParagraphPanelState::default();
        pp2.left_indent = 7.0;
        sync_from_wrappers(&mut pp2, &[a, c]);
        assert_eq!(pp2.left_indent, 10.0, "an agreed indent was not taken");
    }

    /// Where the paragraphs differ in Hyphenate its box shows a dash, which is a
    /// null; a marker that says nothing counts as off. Swift twin:
    /// `hyphenateIsNullWhereTheParagraphsDiffer`.
    #[test]
    fn hyphenate_is_null_where_the_paragraphs_differ() {
        let of = |v: Option<bool>| { let mut w = wrapper(); w.jas_hyphenate = v; w };
        for (a, b, shown) in [(Some(true), Some(true), Some(true)), (None, Some(false), Some(false)),
                              (Some(true), None, None), (Some(false), Some(true), None)] {
            assert_eq!(shared_hyphenate(&[of(a), of(b)]), shown, "{a:?} beside {b:?}");
        }
    }

    /// PARAGRAPH.md §Selection model rule 2: a number field on which the
    /// selected paragraphs differ is blank (null) in the panel's scope, each
    /// of the five on its own, and one on which they agree shows its value.
    #[test]
    fn live_values_blank_a_number_on_which_the_paragraphs_differ() {
        use crate::geometry::element::Element;
        let write: [(&str, fn(&mut Tspan, f64)); 5] = [
            ("left_indent", |w, v| w.jas_left_indent = Some(v)),
            ("right_indent", |w, v| w.jas_right_indent = Some(v)),
            ("first_line_indent", |w, v| w.text_indent = Some(v)),
            ("space_before", |w, v| w.jas_space_before = Some(v)),
            ("space_after", |w, v| w.jas_space_after = Some(v)),
        ];
        for (differs, _) in &write {
            let (mut a, mut b) = (wrapper(), wrapper());
            for (field, set) in &write {
                set(&mut a, 12.0);
                set(&mut b, if field == differs { 24.0 } else { 12.0 });
            }
            let mut doc = text_doc();
            if let Element::Text(t) = &mut doc.layers[0] {
                t.tspans = vec![a, body("one"), b, body("two")];
            }
            let shown = live_values(&doc);
            for (field, _) in &write {
                let want = if field == differs { serde_json::Value::Null } else { serde_json::json!(12.0) };
                assert_eq!(shown[*field], want, "{field}, where {differs} differs");
            }
        }
    }

    /// **THE TWO DERIVED PREDICATES, WHICH THE PANEL'S OWN YAML MAKES AN
    /// OBLIGATION:** *"Native apps overwrite on selection change; flask demo
    /// keeps the default."* Both default to TRUE, so an engine that does not
    /// overwrite them reports every control enabled on an EMPTY selection —
    /// a green that is wrong in the permissive direction.
    #[test]
    fn live_values_derives_the_two_predicates_from_the_selection() {
        use crate::document::document::Document;
        let v = |d: &Document, k: &str| live_values(d).get(k).and_then(|x| x.as_bool());

        // Empty selection: neither holds, against a YAML default of true.
        let empty = Document::default();
        assert_eq!(v(&empty, "text_selected"), Some(false),
                   "an empty selection reported text selected");
        assert_eq!(v(&empty, "area_text_selected"), Some(false));

        // A point-text element (width/height 0) is text but NOT area text,
        // which is what gates the JUSTIFY_* controls and the indents.
        let point = text_doc();
        assert_eq!(v(&point, "text_selected"), Some(true));
        assert_eq!(v(&point, "area_text_selected"), Some(false),
                   "point text was reported as area text");

        // And every field key is present beside them, so the scope a widget
        // binds against is complete rather than partly store-backed.
        let m = live_values(&point);
        for f in FIELDS {
            assert!(m.contains_key(f), "live_values omits the declared field {f}");
        }
        assert_eq!(m.len(), FIELDS.len() + 2,
                   "live_values exposes something the panel does not declare");
    }

    /// A negative first-line indent is a HANGING indent and is a real value —
    /// it must survive the identity-value rule, which keys on zero and not on
    /// sign.
    #[test]
    fn a_negative_first_line_indent_is_written() {
        let mut model = crate::document::model::Model::new(text_doc(), None);
        let mut pp = ParagraphPanelState::default();
        pp.set_field("first_line_indent", &serde_json::json!(-8.0));
        apply_to_selection(&mut model, &pp);
        assert_eq!(wrapper_of(&model).text_indent, Some(-8.0));
    }

    /// **THE SCOPING LAW, AND IT IS THIS NODE'S CLOBBER GUARD.** The apply is
    /// whole-panel, so it is tempting to read it as "the wrapper is rebuilt
    /// from panel state" — it is NOT. It writes the TEN attributes the panel
    /// owns and must leave the rest of the wrapper alone; the justification
    /// and hyphenation detail (`jas_word_spacing_*`, `jas_glyph_scaling_*`,
    /// `jas_hyphenate_limit` …) belongs to the Justification and Hyphenation
    /// dialogs, and an alignment click that cleared them would be a silent
    /// data loss with no panel showing it.
    ///
    /// ⚠️ The arm does NOT restate which ten the panel owns — that list IS
    /// `apply_to_selection`, and an arm repeating it would agree with it by
    /// construction and survive any change to it. It asserts the COMPLEMENT:
    /// these attributes are not the panel's, so they must be exactly what the
    /// element had.
    #[test]
    fn an_alignment_edit_leaves_the_justification_detail_alone() {
        use crate::geometry::element::Element;
        let mut doc = text_doc();
        // Seed a wrapper carrying dialog-owned detail the panel cannot express.
        let mut w = wrapper();
        w.jas_word_spacing_min = Some(0.8);
        w.jas_word_spacing_desired = Some(1.0);
        w.jas_word_spacing_max = Some(1.33);
        w.jas_glyph_scaling_min = Some(0.97);
        w.jas_hyphenate_limit = Some(2.0);
        w.jas_hyphenate_zone = Some(36.0);
        w.jas_single_word_justify = Some("full_justify".into());
        if let Some(Element::Text(t)) = doc.get_element(&vec![0]) {
            let mut nt = t.clone();
            nt.tspans = vec![w, body("hello")];
            doc = doc.replace_element(&vec![0], Element::Text(nt));
        } else {
            panic!("fixture is not a Text element");
        }
        let mut model = crate::document::model::Model::new(doc, None);

        let mut pp = ParagraphPanelState::default();
        pp.set_field("align_center", &serde_json::json!(true));
        assert!(apply_to_selection(&mut model, &pp));

        let w = wrapper_of(&model);
        // The edit landed...
        assert_eq!(w.text_align.as_deref(), Some("center"), "the edit did not land");
        // ...and nothing the panel does not own was touched.
        assert_eq!(w.jas_word_spacing_min, Some(0.8), "justification was clobbered");
        assert_eq!(w.jas_word_spacing_desired, Some(1.0));
        assert_eq!(w.jas_word_spacing_max, Some(1.33));
        assert_eq!(w.jas_glyph_scaling_min, Some(0.97));
        assert_eq!(w.jas_hyphenate_limit, Some(2.0));
        assert_eq!(w.jas_hyphenate_zone, Some(36.0));
        assert_eq!(w.jas_single_word_justify.as_deref(), Some("full_justify"));
    }

    /// **A KEY THAT OWNS NO ATTRIBUTE MUST NOT REACH THE DOCUMENT**, and the
    /// refusal is asserted by its return value rather than by "the document
    /// did not change" — which would also pass if the apply were dead.
    #[test]
    fn apply_field_refuses_a_derived_predicate() {
        let mut model = crate::document::model::Model::new(text_doc(), None);
        let store = crate::interpreter::state_store::StateStore::new();
        assert!(!apply_field(&mut model, &store, "text_selected"));
        assert!(!apply_field(&mut model, &store, "area_text_selected"));
        assert!(!apply_field(&mut model, &store, "not_a_field"));
        // Anti-vacuity: a REAL key through the same door does write, so the
        // three refusals above are the guard and not a dead function.
        assert!(apply_field(&mut model, &store, "align_left"));
    }
}

// ---------------------------------------------------------------------------
// The Justification and Hyphenation dialogs' OK
// ---------------------------------------------------------------------------
//
// Moved out of the web-gated `AppState` (2026-10-15) so the ENGINE's OK writes
// the document too; the web app calls the same two functions. Each field is an
// `Option`: `None` is a field the dialog left blank (the paragraphs differ,
// PARAGRAPH.md "Mixed selection"), which leaves every paragraph's own
// attribute. A value at its identity default omits the attribute.

/// The 11 Justification-dialog field values. `None` leaves the wrappers' own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JustificationDialogValues {
    pub word_spacing_min: Option<f64>,
    pub word_spacing_desired: Option<f64>,
    pub word_spacing_max: Option<f64>,
    pub letter_spacing_min: Option<f64>,
    pub letter_spacing_desired: Option<f64>,
    pub letter_spacing_max: Option<f64>,
    pub glyph_scaling_min: Option<f64>,
    pub glyph_scaling_desired: Option<f64>,
    pub glyph_scaling_max: Option<f64>,
    pub auto_leading: Option<f64>,
    pub single_word_justify: Option<String>,
}

impl JustificationDialogValues {
    /// Read the values from the open dialog's fields, by their dialog keys.
    pub fn from_dialog(get: impl Fn(&str) -> Option<serde_json::Value>) -> Self {
        let f = |k: &str| get(k).and_then(|v| v.as_f64());
        Self {
            word_spacing_min: f("word_spacing_min"),
            word_spacing_desired: f("word_spacing_desired"),
            word_spacing_max: f("word_spacing_max"),
            letter_spacing_min: f("letter_spacing_min"),
            letter_spacing_desired: f("letter_spacing_desired"),
            letter_spacing_max: f("letter_spacing_max"),
            glyph_scaling_min: f("glyph_scaling_min"),
            glyph_scaling_desired: f("glyph_scaling_desired"),
            glyph_scaling_max: f("glyph_scaling_max"),
            auto_leading: f("auto_leading"),
            single_word_justify: get("single_word_justify")
                .and_then(|v| v.as_str().map(String::from)),
        }
    }
}

/// The 8 Hyphenation-dialog field values (the master and 7 details).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HyphenationDialogValues {
    pub hyphenate: Option<bool>,
    pub min_word: Option<f64>,
    pub min_before: Option<f64>,
    pub min_after: Option<f64>,
    pub limit: Option<f64>,
    pub zone: Option<f64>,
    pub bias: Option<f64>,
    pub capitalized: Option<bool>,
}

impl HyphenationDialogValues {
    /// Read the values from the open dialog's fields, by their dialog keys.
    pub fn from_dialog(get: impl Fn(&str) -> Option<serde_json::Value>) -> Self {
        let f = |k: &str| get(k).and_then(|v| v.as_f64());
        let b = |k: &str| get(k).and_then(|v| v.as_bool());
        Self {
            hyphenate: b("hyphenate"),
            min_word: f("hyphenate_min_word"),
            min_before: f("hyphenate_min_before"),
            min_after: f("hyphenate_min_after"),
            limit: f("hyphenate_limit"),
            zone: f("hyphenate_zone"),
            bias: f("hyphenate_bias"),
            capitalized: b("hyphenate_capitalized"),
        }
    }
}

/// `Some(None)` at the identity default (omit), `Some(Some(v))` otherwise,
/// `None` for a blank field (leave the wrapper's own).
fn opt_n(value: Option<f64>, default: f64) -> Option<Option<f64>> {
    value.map(|v| if (v - default).abs() < 1e-6 { None } else { Some(v) })
}

/// A checkbox: off is the identity (omit).
fn opt_b(value: Option<bool>) -> Option<Option<bool>> {
    value.map(|v| if !v { None } else { Some(true) })
}

/// Write `write` onto every paragraph wrapper of every selected Text /
/// TextPath, repairing the wrapper first. One `edit_document`, so the whole
/// OK is ONE undo step. A preview the dialog shows is taken back first, so that
/// one undo leads to the document the dialog opened on. Returns whether
/// anything was selected to write.
fn write_selected_wrappers(
    model: &mut crate::document::model::Model, write: impl Fn(&mut Tspan),
) -> bool {
    use crate::geometry::element::Element;
    model.restore_preview_snapshot();
    let mut doc = model.document().clone();
    let paths: Vec<Vec<usize>> = doc.selection.iter()
        .filter(|es| matches!(doc.get_element(&es.path),
                              Some(Element::Text(_)) | Some(Element::TextPath(_))))
        .map(|es| es.path.clone())
        .collect();
    if paths.is_empty() { return false; }
    let rewrite = |tspans: &Vec<Tspan>| {
        let mut tspans = tspans.clone();
        for i in ensure_paragraph_wrapper(&mut tspans) {
            write(&mut tspans[i]);
        }
        tspans
    };
    for path in paths {
        let new_elem = match doc.get_element(&path) {
            Some(Element::Text(t)) => {
                let mut nt = t.clone();
                nt.tspans = rewrite(&t.tspans);
                Element::Text(nt)
            }
            Some(Element::TextPath(tp)) => {
                let mut ntp = tp.clone();
                ntp.tspans = rewrite(&tp.tspans);
                Element::TextPath(ntp)
            }
            _ => continue,
        };
        doc = doc.replace_element(&path, new_elem);
    }
    model.edit_document(doc);
    true
}

/// The Preview of the dialog named `dialog`: what its OK would write, on the
/// document without an undo step. The caller has put back the document the
/// dialog opened on. False for a name that is neither dialog.
pub fn preview_dialog(
    model: &mut crate::document::model::Model, dialog: &str, get: impl Fn(&str) -> Option<serde_json::Value>,
) -> bool {
    use crate::document::model::{Model, NonUndoableIntent};
    let mut shown = Model::new(model.document().clone(), None);
    match dialog {
        "paragraph_justification" => apply_justification_dialog(&mut shown, &JustificationDialogValues::from_dialog(get)),
        "paragraph_hyphenation" => apply_hyphenation_dialog(&mut shown, &HyphenationDialogValues::from_dialog(get)),
        _ => return false,
    };
    model.set_document_unbracketed(shown.document().clone(), NonUndoableIntent::PreviewReapply);
    true
}

/// **Justification's OK**: the 11 values onto every selected paragraph
/// wrapper. Identity defaults (PARAGRAPH.md §Justification Dialog): word
/// spacing 80/100/133, letter spacing 0/0/0, glyph scaling 100/100/100,
/// auto leading 120, single-word justify `justify`.
pub fn apply_justification_dialog(
    model: &mut crate::document::model::Model, v: &JustificationDialogValues,
) -> bool {
    let ws_min = opt_n(v.word_spacing_min, 80.0);
    let ws_des = opt_n(v.word_spacing_desired, 100.0);
    let ws_max = opt_n(v.word_spacing_max, 133.0);
    let ls_min = opt_n(v.letter_spacing_min, 0.0);
    let ls_des = opt_n(v.letter_spacing_desired, 0.0);
    let ls_max = opt_n(v.letter_spacing_max, 0.0);
    let gs_min = opt_n(v.glyph_scaling_min, 100.0);
    let gs_des = opt_n(v.glyph_scaling_desired, 100.0);
    let gs_max = opt_n(v.glyph_scaling_max, 100.0);
    let auto_leading = opt_n(v.auto_leading, 120.0);
    let single_word_justify = v.single_word_justify.clone()
        .map(|s| (s != "justify").then_some(s));
    write_selected_wrappers(model, |w| {
        if let Some(x) = ws_min { w.jas_word_spacing_min = x; }
        if let Some(x) = ws_des { w.jas_word_spacing_desired = x; }
        if let Some(x) = ws_max { w.jas_word_spacing_max = x; }
        if let Some(x) = ls_min { w.jas_letter_spacing_min = x; }
        if let Some(x) = ls_des { w.jas_letter_spacing_desired = x; }
        if let Some(x) = ls_max { w.jas_letter_spacing_max = x; }
        if let Some(x) = gs_min { w.jas_glyph_scaling_min = x; }
        if let Some(x) = gs_des { w.jas_glyph_scaling_desired = x; }
        if let Some(x) = gs_max { w.jas_glyph_scaling_max = x; }
        if let Some(x) = auto_leading { w.jas_auto_leading = x; }
        if let Some(x) = &single_word_justify { w.jas_single_word_justify = x.clone(); }
    })
}

/// **Hyphenation's OK**: the master and 7 details onto every selected
/// paragraph wrapper. Identity defaults: master off, min word 6, min before 2,
/// min after 2 (ruled 2026-10-15 (A2): what the layout reads an absent
/// attribute as), limit 0, zone 0, bias 0, capitalized off.
pub fn apply_hyphenation_dialog(
    model: &mut crate::document::model::Model, v: &HyphenationDialogValues,
) -> bool {
    let hyph = opt_b(v.hyphenate);
    let min_word = opt_n(v.min_word, 6.0);
    let min_before = opt_n(v.min_before, 2.0);
    let min_after = opt_n(v.min_after, 2.0);
    let limit = opt_n(v.limit, 0.0);
    let zone = opt_n(v.zone, 0.0);
    let bias = opt_n(v.bias, 0.0);
    let capitalized = opt_b(v.capitalized);
    write_selected_wrappers(model, |w| {
        if let Some(x) = hyph { w.jas_hyphenate = x; }
        if let Some(x) = min_word { w.jas_hyphenate_min_word = x; }
        if let Some(x) = min_before { w.jas_hyphenate_min_before = x; }
        if let Some(x) = min_after { w.jas_hyphenate_min_after = x; }
        if let Some(x) = limit { w.jas_hyphenate_limit = x; }
        if let Some(x) = zone { w.jas_hyphenate_zone = x; }
        if let Some(x) = bias { w.jas_hyphenate_bias = x; }
        if let Some(x) = capitalized { w.jas_hyphenate_capitalized = x; }
    })
}
