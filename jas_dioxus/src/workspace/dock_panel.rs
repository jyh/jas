//! Dock panel rendering: anchored dock groups and floating docks.
//!
//! Extracted from `app.rs` to keep that file focused on top-level
//! application wiring.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;

use super::app_state::{Act, AppState};
use super::theme::*;
use super::workspace::{
    DockEdge, DockId, DragPayload, DropTarget, GroupAddr, PanelAddr, PanelGroup, PanelKind,
};
use crate::interpreter::workspace::{Workspace, panel_kind_to_content_id};
use crate::panels::panel_menu_state::{PanelMenuOpen, PanelMenuState, MenuBarState};

/// Convert a ToolKind to its YAML snake_case name.
fn tool_kind_name(kind: crate::tools::tool::ToolKind) -> &'static str {
    use crate::tools::tool::ToolKind;
    match kind {
        ToolKind::Selection => "selection",
        ToolKind::PartialSelection => "partial_selection",
        ToolKind::InteriorSelection => "interior_selection",
        ToolKind::MagicWand => "magic_wand",
        ToolKind::Pen => "pen",
        ToolKind::AddAnchorPoint => "add_anchor",
        ToolKind::DeleteAnchorPoint => "delete_anchor",
        ToolKind::AnchorPoint => "anchor_point",
        ToolKind::Pencil => "pencil",
        ToolKind::Paintbrush => "paintbrush",
        ToolKind::BlobBrush => "blob_brush",
        ToolKind::PathEraser => "path_eraser",
        ToolKind::Smooth => "smooth",
        ToolKind::Type => "type",
        ToolKind::TypeOnPath => "type_on_path",
        ToolKind::Line => "line",
        ToolKind::Rect => "rect",
        ToolKind::RoundedRect => "rounded_rect",
        ToolKind::Ellipse => "ellipse",
        ToolKind::Polygon => "polygon",
        ToolKind::Star => "star",
        ToolKind::Lasso => "lasso",
        ToolKind::Scale => "scale",
        ToolKind::Rotate => "rotate",
        ToolKind::Shear => "shear",
        ToolKind::Hand => "hand",
        ToolKind::Zoom => "zoom",
        ToolKind::Artboard => "artboard",
        ToolKind::Eyedropper => "eyedropper",
        ToolKind::Gradient => "gradient",
    }
}

// ---------------------------------------------------------------------------
// Live panel state — computed from AppState for YAML eval context
// ---------------------------------------------------------------------------

/// Build panel state overrides from the live AppState so that the YAML
/// eval context reflects the current color mode and active color values.
/// Build the selection-level predicates referenced by yaml expressions
/// (``selection_has_mask``, ``selection_mask_clip``,
/// ``selection_mask_invert``) per OPACITY.md § States. Mixed selections
/// count as "no mask"; the mask's clip / invert are read from the
/// first selected element's mask, driving the "first-wins" bindings
/// on CLIP_CHECKBOX / INVERT_MASK_CHECKBOX.
pub(crate) fn build_selection_predicates(st: &AppState) -> serde_json::Map<String, serde_json::Value> {
    // W2b-8: the law is the ungated `interpreter::mask_facts`, because the
    // ENGINE needs these five too — the YAML binds them by BARE NAME and two
    // of them are the bound expressions of checkboxes, whose press writes the
    // NEGATION of what it reads. This is the web path's door to it.
    match st.tab() {
        Some(t) => crate::interpreter::mask_facts::selection_predicates(&t.model),
        None => {
            // No tab: the same defaults the predicates give for an empty
            // document, so the two paths cannot disagree about "nothing open".
            let mut m = serde_json::Map::new();
            for k in crate::interpreter::mask_facts::BARE_FACTS {
                m.insert(k.into(), serde_json::Value::Bool(k == "selection_mask_linked"));
            }
            m
        }
    }
}

/// The Stroke panel's `panel.*` fields, for its body and its menu alike (row
/// 793): the panel's own state, and over it the shared `stroke_host::live_values`,
/// so that the web and the engine agree key for key, a blank for each field that
/// the ranges of a text differ in too.
pub(crate) fn stroke_panel_fields(st: &AppState) -> serde_json::Map<String, serde_json::Value> {
    use serde_json::Value as J;
    let mut m = serde_json::Map::new();
    let sp = &st.stroke_panel;
    m.insert("weight".into(), serde_json::json!(sp.weight));
    m.insert("cap".into(), J::String(sp.cap.clone()));
    m.insert("join".into(), J::String(sp.join.clone()));
    m.insert("start_arrowhead".into(), J::String(sp.start_arrowhead.clone()));
    m.insert("end_arrowhead".into(), J::String(sp.end_arrowhead.clone()));
    m.insert("start_arrowhead_scale".into(), serde_json::json!(sp.start_arrowhead_scale));
    m.insert("end_arrowhead_scale".into(), serde_json::json!(sp.end_arrowhead_scale));
    m.insert("arrow_align".into(), J::String(sp.arrow_align.clone()));
    m.insert("miter_limit".into(), serde_json::json!(sp.miter_limit));
    m.insert("align_stroke".into(), J::String(sp.align.clone()));
    m.insert("dashed".into(), J::Bool(sp.dashed));
    m.insert("dash_align_anchors".into(), J::Bool(sp.dash_align_anchors));
    m.insert("dash_1".into(), serde_json::json!(sp.dash_1));
    m.insert("gap_1".into(), serde_json::json!(sp.gap_1));
    m.insert("dash_2".into(), sp.dash_2.map_or(J::Null, |v| serde_json::json!(v)));
    m.insert("gap_2".into(), sp.gap_2.map_or(J::Null, |v| serde_json::json!(v)));
    m.insert("dash_3".into(), sp.dash_3.map_or(J::Null, |v| serde_json::json!(v)));
    m.insert("gap_3".into(), sp.gap_3.map_or(J::Null, |v| serde_json::json!(v)));
    m.extend(st.beside_the_document(|doc, default| crate::interpreter::stroke_host::live_values(doc, sp, default)));
    // link_arrowhead_scale is a UI-only flag (not an element attribute), so it
    // stays panel-state even under a selection.
    m.insert("link_arrowhead_scale".into(), J::Bool(sp.link_arrowhead_scale));
    m.insert("profile".into(), J::String(sp.profile.clone()));
    m.insert("profile_flipped".into(), J::Bool(sp.profile_flipped));
    m
}

pub(crate) fn build_live_panel_overrides(st: &AppState) -> serde_json::Map<String, serde_json::Value> {
    use crate::interpreter::color_util::panel_channels;
    use serde_json::Value as J;

    let mode_str = match st.color_panel_mode {
        super::color_panel_view::ColorMode::Grayscale => "grayscale",
        super::color_panel_view::ColorMode::Hsb => "hsb",
        super::color_panel_view::ColorMode::Rgb => "rgb",
        super::color_panel_view::ColorMode::Cmyk => "cmyk",
        super::color_panel_view::ColorMode::WebSafeRgb => "web_safe_rgb",
    };
    let mut m = serde_json::Map::new();
    m.insert("mode".into(), J::String(mode_str.into()));

    // Resolve the "active color" the color panel should reflect.
    // Priority: the selection's uniform fill/stroke (so changing
    // selection updates the sliders) → tab default → app default.
    // Without this, active_color() returned only the tab/app default,
    // which is unchanged when the user clicks a differently-colored
    // shape on the canvas — the sliders would stay stuck on the old
    // panel-init values.
    let panel_color: Option<crate::geometry::element::Color> = {
        use crate::document::controller::{FillSummary, StrokeSummary,
            selection_stroke_summary};
        st.tab().and_then(|t| {
            if st.fill_on_top {
                match st.active_fill_summary() {
                    FillSummary::Uniform(Some(f)) => Some(f.color),
                    FillSummary::Uniform(None) => None,
                    _ => t.model.default_fill.map(|f| f.color),
                }
            } else {
                match selection_stroke_summary(t.model.document()) {
                    StrokeSummary::Uniform(Some(s)) => Some(s.color),
                    StrokeSummary::Uniform(None) => None,
                    _ => t.model.default_stroke.map(|s| s.color),
                }
            }
        }).or_else(|| {
            if st.fill_on_top {
                st.app_default_fill.map(|f| f.color)
            } else {
                st.app_default_stroke.map(|s| s.color)
            }
        })
    };

    // Compute slider values from the resolved active color. The derivation —
    // quantise the float colour to three 8-bit values, THEN convert those to
    // hue / saturation / brightness / CMYK / hex — lives in `panel_channels` so
    // that the other port and the shared corpus
    // (test_fixtures/algorithms/color_convert.json) can hold the same function
    // to the same order rather than each rewriting the arithmetic.
    if let Some(color) = panel_color {
        let (rf, gf, bf, _) = color.to_rgba();
        let ch = panel_channels(rf, gf, bf);
        let num = |v: i64| J::Number(serde_json::Number::from(v));
        m.insert("r".into(), num(ch.r as i64));
        m.insert("g".into(), num(ch.g as i64));
        m.insert("bl".into(), num(ch.bl as i64));
        m.insert("h".into(), num(ch.h as i64));
        m.insert("s".into(), num(ch.s as i64));
        m.insert("b".into(), num(ch.b as i64));
        m.insert("c".into(), num(ch.c as i64));
        m.insert("m".into(), num(ch.m as i64));
        m.insert("y".into(), num(ch.y as i64));
        m.insert("k".into(), num(ch.k as i64));
        m.insert("hex".into(), J::String(ch.hex));
    }

    m.extend(stroke_panel_fields(st));

    // ── Swatches panel overrides ────────────────────────────
    // Mirror SwatchesPanelState so the swatches panel's bind
    // expressions (panel.selected_swatches, panel.selected_library,
    // panel.open_libraries, panel.thumbnail_size) resolve against
    // the live state instead of the YAML defaults.
    let swp = &st.swatches_panel;
    m.insert("selected_swatches".into(), serde_json::Value::Array(
        swp.selected_swatches.iter().map(|&i| serde_json::json!(i)).collect()));
    m.insert("selected_library".into(), J::String(swp.selected_library.clone()));
    m.insert("open_libraries".into(), swp.open_libraries.clone());
    m.insert("thumbnail_size".into(), J::String(swp.thumbnail_size.clone()));
    // The recent colours are `active_document.recent_colors` now
    // (`build_active_document_view`), not a panel key.

    // ── Character panel overrides ───────────────────────────
    // The controls show the selected text's settings, or, while it is being
    // typed in, those of the letters selected or of the letter typed next
    // (`AppState::shown_character_values`, which the menu reads too). With no
    // text selected the panel's own state stands.
    let cp = &st.character_panel;
    // A panel-local UI flag, not a text attribute, so it stands whatever is
    // selected: the Snap to Glyph section's `visible` reads it (row 215).
    m.insert("snap_to_glyph_visible".into(), J::Bool(cp.snap_to_glyph_visible));
    let live = st.shown_character_values();
    if !live.is_empty() {
        m.extend(live);
    } else {
        m.insert("font_family".into(), J::String(cp.font_family.clone()));
        m.insert("font_size".into(), serde_json::json!(cp.font_size));
        m.insert("style_name".into(), J::String(cp.style_name.clone()));
        m.insert("underline".into(), J::Bool(cp.underline));
        m.insert("strikethrough".into(), J::Bool(cp.strikethrough));
        m.insert("all_caps".into(), J::Bool(cp.all_caps));
        m.insert("small_caps".into(), J::Bool(cp.small_caps));
        m.insert("superscript".into(), J::Bool(cp.superscript));
        m.insert("subscript".into(), J::Bool(cp.subscript));
        m.insert("baseline_shift".into(), serde_json::json!(cp.baseline_shift));
        m.insert("leading".into(), serde_json::json!(cp.leading));
        m.insert("tracking".into(), serde_json::json!(cp.tracking));
        m.insert("language".into(), J::String(cp.language.clone()));
        m.insert("anti_aliasing".into(), J::String(cp.anti_aliasing.clone()));
        m.insert("no_break".into(), J::Bool(cp.no_break));
        m.insert("character_rotation".into(), serde_json::json!(cp.character_rotation));
        m.insert("horizontal_scale".into(), serde_json::json!(cp.horizontal_scale));
        m.insert("vertical_scale".into(), serde_json::json!(cp.vertical_scale));
        // No selection: show the stored panel value (default "Auto").
        let kerning_display = if cp.kerning.is_empty() {
            "Auto".to_string()
        } else {
            cp.kerning.clone()
        };
        m.insert("kerning".into(), J::String(kerning_display));
    }

    // ── Paragraph panel — text-kind gating (Phase 3a) + attr reads (Phase 3b/c) ──
    // PARAGRAPH.md §Text-kind gating disables JUSTIFY_*, indents,
    // hyphenate, and hanging punctuation when any selected text
    // element is non-area (point text or text-on-path). The bare
    // alignments, space-before/after, and list dropdowns gate on
    // text_selected only.
    //
    // Phase 3b/c iterates every paragraph wrapper tspan in every
    // selected text element and aggregates the panel-surface attrs.
    // When all wrappers agree on a value, the panel reflects it. When
    // they disagree (mixed state per PARAGRAPH.md §Selection model), a
    // number is null, which is a blank field (rule 2), and the seven
    // alignments are off (rule 3); for the two lists and the checkboxes
    // the override is omitted, so the panel retains its prior value.
    let mut any_text = false;
    let mut all_area = true;
    let mut wrappers: Vec<crate::geometry::tspan::Tspan> = Vec::new();
    if let Some(tab) = st.tab() {
        let doc = tab.model.document();
        for es in doc.selection.iter() {
            if let Some(el) = doc.get_element(&es.path) {
                match el {
                    crate::geometry::element::Element::Text(t) => {
                        any_text = true;
                        if !(t.width > 0.0 && t.height > 0.0) {
                            all_area = false;
                        }
                    }
                    crate::geometry::element::Element::TextPath(_) => {
                        any_text = true;
                        all_area = false;
                    }
                    _ => {}
                }
            }
        }
        wrappers = crate::interpreter::paragraph_host::effective_selected_wrappers(doc);
    }
    m.insert("text_selected".into(), J::Bool(any_text));
    m.insert("area_text_selected".into(), J::Bool(any_text && all_area));

    // Always seed every paragraph control from the typed panel state
    // first; selection-derived overrides below shadow these on agree.
    // This way Phase 4 panel writes show up immediately even with no
    // selection (the panel becomes self-consistent after a click).
    let pp = &st.paragraph_panel;
    m.insert("align_left".into(), J::Bool(pp.align_left));
    m.insert("align_center".into(), J::Bool(pp.align_center));
    m.insert("align_right".into(), J::Bool(pp.align_right));
    m.insert("justify_left".into(), J::Bool(pp.justify_left));
    m.insert("justify_center".into(), J::Bool(pp.justify_center));
    m.insert("justify_right".into(), J::Bool(pp.justify_right));
    m.insert("justify_all".into(), J::Bool(pp.justify_all));
    m.insert("bullets".into(), J::String(pp.bullets.clone()));
    m.insert("numbered_list".into(), J::String(pp.numbered_list.clone()));
    m.insert("left_indent".into(), serde_json::json!(pp.left_indent));
    m.insert("right_indent".into(), serde_json::json!(pp.right_indent));
    m.insert("first_line_indent".into(), serde_json::json!(pp.first_line_indent));
    m.insert("space_before".into(), serde_json::json!(pp.space_before));
    m.insert("space_after".into(), serde_json::json!(pp.space_after));
    m.insert("hyphenate".into(), J::Bool(pp.hyphenate));
    m.insert("hanging_punctuation".into(), J::Bool(pp.hanging_punctuation));

    // Aggregate across all wrappers. Each wrapper's effective value
    // is the field if Some, else the panel/YAML default. We collect
    // distinct values; one distinct value → write it; >1 distinct →
    // null for a number, else omit the override; 0 wrappers → omit it
    // (panel keeps the typed-struct seed).
    fn agree<T: PartialEq + Clone>(values: &[T]) -> Option<T> {
        let first = values.first()?.clone();
        if values.iter().all(|v| *v == first) { Some(first) } else { None }
    }
    if !wrappers.is_empty() {
        // A number on which they differ is null, a blank field.
        for (field, shared) in crate::interpreter::paragraph_host::shared_numbers(&wrappers) {
            m.insert(field.into(), serde_json::json!(shared));
        }
        // And so is Hyphenate, whose box then shows a dash.
        m.insert("hyphenate".into(), serde_json::json!(crate::interpreter::paragraph_host::shared_hyphenate(&wrappers)));
        let hps: Vec<bool> = wrappers.iter()
            .map(|w| w.jas_hanging_punctuation.unwrap_or(false)).collect();
        if let Some(v) = agree(&hps) {
            m.insert("hanging_punctuation".into(), J::Bool(v));
        }
        // Single backing attr split into two panel dropdowns. We
        // aggregate the raw list-style value first, then route to
        // bullets / numbered_list based on the prefix.
        let styles: Vec<String> = wrappers.iter()
            .map(|w| w.jas_list_style.clone().unwrap_or_default()).collect();
        if let Some(ls) = agree(&styles) {
            if ls.starts_with("bullet-") {
                m.insert("bullets".into(), J::String(ls));
                m.insert("numbered_list".into(), J::String("".into()));
            } else if ls.starts_with("num-") {
                m.insert("numbered_list".into(), J::String(ls));
                m.insert("bullets".into(), J::String("".into()));
            } else {
                // Empty string (no marker) — clear both dropdowns.
                m.insert("bullets".into(), J::String("".into()));
                m.insert("numbered_list".into(), J::String("".into()));
            }
        }
        // Aggregate alignment from text_align + text_align_last. Reset all 7
        // first so a mixed selection shows all seven off (PARAGRAPH.md rule 3)
        // and clicking Align Left sends true.
        let tas: Vec<String> = wrappers.iter()
            .map(|w| w.text_align.clone().unwrap_or_else(|| "left".into())).collect();
        let tals: Vec<String> = wrappers.iter()
            .map(|w| w.text_align_last.clone().unwrap_or_default()).collect();
        for k in &["align_left", "align_center", "align_right",
                   "justify_left", "justify_center", "justify_right", "justify_all"] {
            m.insert((*k).into(), J::Bool(false));
        }
        if let (Some(ta), Some(tal)) = (agree(&tas), agree(&tals)) {
            let key = match (ta.as_str(), tal.as_str()) {
                ("center", _) => "align_center",
                ("right", _) => "align_right",
                ("justify", "left") => "justify_left",
                ("justify", "center") => "justify_center",
                ("justify", "right") => "justify_right",
                ("justify", "justify") => "justify_all",
                _ => "align_left",
            };
            m.insert(key.into(), J::Bool(true));
        }
    }

    // ── Opacity panel overrides ─────────────────────────────
    // The panel's own fields, and over them the opacity and the mode of what
    // is selected.
    // `blend_mode` is serialized via serde (snake_case). The key is
    // named `blend_mode` rather than `mode` to avoid colliding with
    // the Color panel's state.mode.
    let op = &st.opacity_panel;
    let blend_mode_json = serde_json::to_value(op.blend_mode)
        .unwrap_or_else(|_| J::String("normal".into()));
    m.insert("blend_mode".into(), blend_mode_json);
    m.insert("opacity".into(), serde_json::json!(op.opacity));
    if let Some(tab) = st.tab() {
        m.extend(crate::interpreter::properties_host::opacity_values(tab.model.document()));
    }
    m.insert("thumbnails_hidden".into(), J::Bool(op.thumbnails_hidden));
    m.insert("options_shown".into(), J::Bool(op.options_shown));
    m.insert("new_masks_clipping".into(), J::Bool(op.new_masks_clipping));
    m.insert("new_masks_inverted".into(), J::Bool(op.new_masks_inverted));

    // ── Align panel overrides ─────────────────────────────────
    // Surface AlignPanelState so panel.align_to / panel.key_object_path
    // / panel.distribute_spacing_value / panel.use_preview_bounds
    // re-evaluate after set_align_to / set_panel_state effects.
    // Without this the Align To radio buttons don't toggle their
    // checked highlight when the user picks a different target.
    let ap = &st.align_panel;
    m.insert("align_to".into(), J::String(ap.align_to.as_str().into()));
    m.insert(
        "key_object_path".into(),
        match &st.align_key() {
            Some(p) => serde_json::json!({"__path__": p}),
            None => J::Null,
        },
    );
    m.insert("distribute_spacing_value".into(), serde_json::json!(ap.distribute_spacing));
    m.insert("use_preview_bounds".into(), J::Bool(ap.use_preview_bounds));

    // ── Artboards panel overrides ─────────────────────────────
    // panel.renaming_artboard reflects which row's inline editor is
    // open. Without this, the row template's bind.visible expressions
    // can't toggle between the static name and the text_input.
    m.insert(
        "renaming_artboard".into(),
        match st.artboards_renaming() {
            Some(id) => J::String(id),
            None => J::Null,
        },
    );
    m.insert(
        "artboards_panel_selection".into(),
        J::Array(
            st.artboards_panel_selection()
                .iter()
                .map(|s| J::String(s.clone()))
                .collect(),
        ),
    );
    m.insert(
        "panel_selection_anchor".into(),
        match st.artboards_panel_anchor() {
            Some(id) => J::String(id),
            None => J::Null,
        },
    );
    m.insert("rearrange_dirty".into(), J::Bool(st.artboards_rearrange_dirty));
    m.insert(
        "reference_point".into(),
        J::String(st.artboards_reference_point.clone()),
    );

    // Symbols panel: the panel-selected master id (or null). Drives the
    // row highlight and the footer buttons' bind.disabled expressions.
    m.insert(
        "selected_symbol".into(),
        match &st.symbols_selected {
            Some(id) => J::String(id.clone()),
            None => J::Null,
        },
    );

    // Concepts panel: the panel-selected concept id (or null), APP-held like
    // the Symbols one. Drives the row highlight and Place Instance's
    // bind.disabled. Absent until row 212 (11-22): on the web a selected
    // concept never highlighted and Place stayed disabled.
    m.insert(
        "selected_concept".into(),
        match &st.concepts_selected {
            Some(id) => J::String(id.clone()),
            None => J::Null,
        },
    );

    // Properties panel: the selection's EVALUATED bounding box (document
    // space, post-transform) in points — decision-5 Part B.1. The keys are
    // prop_-prefixed so they never collide with the Color panel's short y / h
    // keys (this map is applied to every panel by leaf-name match).
    if let Some(tab) = st.tab() {
        m.extend(crate::interpreter::properties_host::live_values(tab.model.document()));
    }
    // Properties constrain-proportions lock — a sticky AppState toggle, so the
    // icon binding (chain_linked / chain_broken) reflects it.
    m.insert("prop_constrain".into(), J::Bool(st.properties_constrain));

    m
}

/// Build a live state map from AppState for the YAML eval context.
/// Includes fill_color, stroke_color, fill_on_top, and other state fields.
pub(crate) fn build_live_state_map(st: &AppState) -> serde_json::Map<String, serde_json::Value> {
    use serde_json::Value as J;

    // Start with workspace defaults
    let ws = Workspace::load();
    let mut m: serde_json::Map<String, serde_json::Value> = ws
        .map(|w| w.state_defaults().into_iter().collect())
        .unwrap_or_default();

    // Overlay per-document declared state values from the active tab; the
    // live typed values below still win.
    if let Some(tab) = st.tab() {
        for (k, v) in &tab.state {
            m.insert(k.clone(), v.clone());
        }
    }

    // Override with live values from AppState
    m.insert("fill_on_top".into(), J::Bool(st.fill_on_top));
    m.insert("active_tool".into(), J::String(tool_kind_name(st.active_tool).into()));
    // The Align panel's four globals, which its actions read back as
    // `state.align_*` (`toggle_use_preview_bounds` sets the negation of what it
    // reads, so a stale default here meant it could never turn off) and its
    // panel `init:` reads on open.
    let ap = &st.align_panel;
    m.insert("align_to".into(), J::String(ap.align_to.as_str().into()));
    m.insert("align_key_object_path".into(), match &st.align_key() {
        Some(p) => serde_json::json!({"__path__": p}),
        None => J::Null,
    });
    // A whole spacing is written as the spec writes it (`0`, not `0.0`), so the
    // starting map equals the reference's (`initial_state_map.json`).
    let d = ap.distribute_spacing;
    m.insert("align_distribute_spacing".into(),
             if d.fract() == 0.0 && d.abs() < 1e15 { serde_json::json!(d as i64) } else { serde_json::json!(d) });
    m.insert("align_use_preview_bounds".into(), J::Bool(ap.use_preview_bounds));
    m.extend(crate::interpreter::renderer::boolean_state(st));

    // Override fill/stroke colors from the active selection's fill /
    // stroke summary (so the Color panel's swatch reflects whatever
    // the user just clicked on the canvas), falling back to the tab
    // / app-level defaults when nothing is selected. `Null` for "the
    // active attribute is None" — see live_fill_stroke_values.
    let (fill_value, stroke_value) = live_fill_stroke_values(st);
    if let Some(v) = fill_value {
        m.insert("fill_color".into(), v);
    }
    if let Some(v) = stroke_value {
        m.insert("stroke_color".into(), v);
    }

    // Mutable swatch libraries for rendering
    m.insert("_swatch_libraries".into(), st.swatch_libraries.clone());
    // Mutable brush libraries for rendering — the Brushes panel binds its
    // per-library disclosure label/tiles to data.brush_libraries[lib.id].
    m.insert("_brush_libraries".into(), st.brush_libraries.clone());
    m.insert("_gradient_libraries".into(), st.gradient_libraries.clone());

    // Document generation counter — changes on every document mutation,
    // ensuring the layers panel re-renders when selection, visibility,
    // lock state, or element structure changes.
    let doc_gen = st.tab().map(|t| t.model.generation()).unwrap_or(0);
    m.insert("_doc_generation".into(), serde_json::Value::Number(doc_gen.into()));

    // Layers panel UI state — included so the panel re-renders when
    // inline rename or twirl state changes.
    if let Some(path) = st.layers_renaming() {
        m.insert("_layers_renaming".into(), serde_json::json!(path));
    }
    let collapsed_count = st.layers_collapsed_paths().len();
    m.insert("_layers_collapsed_count".into(), serde_json::Value::Number(collapsed_count.into()));
    // Include the FULL panel selection paths (not just the count) so
    // clicking from one row to another with the same selection size
    // invalidates the panel memo cache and the row highlights update.
    let panel_sel_count = st.layers_panel_selection().len();
    m.insert("_layers_panel_sel_count".into(), serde_json::Value::Number(panel_sel_count.into()));
    m.insert(
        "_layers_panel_selection".into(),
        serde_json::json!(st.layers_panel_selection()),
    );
    if let Some(ref dt) = st.layers_drag_target {
        m.insert("_layers_drag_target".into(), serde_json::json!(format!("{dt:?}")));
    }
    // Where a dragged row of another list would land (row_drag.rs).
    if let Some(place) = st.row_drag.as_ref().and_then(|d| d.place) {
        m.insert("_row_drag_place".into(), serde_json::json!(place));
    }
    if st.layers_context_menu().is_some() {
        m.insert("_layers_context_menu".into(), serde_json::Value::Bool(true));
    }
    m.insert("_layers_search_query".into(), serde_json::Value::String(st.layers_search_query.clone()));
    m.insert("_layers_isolation_depth".into(), serde_json::Value::Number(st.isolation_stack().len().into()));
    m.insert("_layers_type_filter_count".into(), serde_json::Value::Number(st.layers_type_filter.len().into()));
    m.insert("_layers_filter_open".into(), serde_json::Value::Bool(st.layers_filter_dropdown_open));

    // Stroke-panel toggles read `state.stroke_*` in their `set` effects
    // (Dashed-Line / Link-scales / Flip-profile). Expose the live values so
    // `not state.stroke_dashed` reads the current bool instead of a stale
    // workspace default — otherwise the read is `not null`/`not false` on
    // every click and the checkbox latches on (DASHFIX). Paired with the
    // stroke keys in build_panel_state_subset. EVERY stroke field, not only
    // the three toggles: the Stroke panel's `init` reads `state.stroke_*`, and
    // align / profile / arrow align stayed at the workspace defaults after a
    // verb had moved them (`stroke_profile_actions.json`, 2026-10-11).
    m.extend(stroke_state_entries(&st.stroke_panel));

    m
}

/// The Stroke panel's fields as `state.stroke_*`, from the one struct that
/// holds them. Read by the panel-render map above and by the action ctx
/// (`build_appstate_ctx`), so the two cannot publish different stroke lists.
/// `stroke_width` is not here: both readers take it from the stroke itself.
pub(crate) fn stroke_state_entries(
    sp: &crate::workspace::app_state::StrokePanelState,
) -> serde_json::Map<String, serde_json::Value> {
    let mut m = serde_json::Map::new();
    m.insert("stroke_cap".into(), serde_json::json!(sp.cap));
    m.insert("stroke_join".into(), serde_json::json!(sp.join));
    m.insert("stroke_miter_limit".into(), serde_json::json!(sp.miter_limit));
    m.insert("stroke_align".into(), serde_json::json!(sp.align));
    m.insert("stroke_dashed".into(), serde_json::json!(sp.dashed));
    m.insert("stroke_dash_1".into(), serde_json::json!(sp.dash_1));
    m.insert("stroke_gap_1".into(), serde_json::json!(sp.gap_1));
    m.insert("stroke_dash_2".into(), serde_json::json!(sp.dash_2));
    m.insert("stroke_gap_2".into(), serde_json::json!(sp.gap_2));
    m.insert("stroke_dash_3".into(), serde_json::json!(sp.dash_3));
    m.insert("stroke_gap_3".into(), serde_json::json!(sp.gap_3));
    m.insert("stroke_dash_align_anchors".into(), serde_json::json!(sp.dash_align_anchors));
    m.insert("stroke_start_arrowhead".into(), serde_json::json!(sp.start_arrowhead));
    m.insert("stroke_end_arrowhead".into(), serde_json::json!(sp.end_arrowhead));
    m.insert("stroke_start_arrowhead_scale".into(), serde_json::json!(sp.start_arrowhead_scale));
    m.insert("stroke_end_arrowhead_scale".into(), serde_json::json!(sp.end_arrowhead_scale));
    m.insert("stroke_link_arrowhead_scale".into(), serde_json::json!(sp.link_arrowhead_scale));
    m.insert("stroke_arrow_align".into(), serde_json::json!(sp.arrow_align));
    m.insert("stroke_profile".into(), serde_json::json!(sp.profile));
    m.insert("stroke_profile_flipped".into(), serde_json::json!(sp.profile_flipped));
    // The struct holds every number as f64; the spec's defaults are integers
    // (`stroke_dash_1: 12`), and JSON 12.0 != 12. Publish an integral value as
    // an integer, as the workspace defaults this overlays already are.
    for v in m.values_mut() {
        if let Some(f) = v.as_f64().filter(|f| v.is_f64() && f.is_finite() && f.fract() == 0.0 && f.abs() < 1e15) {
            *v = serde_json::json!(f as i64);
        }
    }
    m
}

/// Resolve the live `fill_color` / `stroke_color` VALUES from the active
/// selection's fill/stroke summary, falling back to the tab- / app-level
/// default.
///
/// Three outcomes, and the middle one is the whole point:
///
/// * `Some(String("#rrggbb"))` — one colour is in force.
/// * `Some(Null)` — the active attribute is explicitly NONE. This must be
///   PUBLISHED, not omitted: `build_live_state_map` starts from the
///   workspace defaults (`fill_color: "#ffffff"`), so omitting the key
///   leaves white standing. That is how the Color panel's None controls
///   (`cp_none_btn`, `cp_none_swatch`) came to clear the fill and move
///   NOTHING a user could see — the swatch kept painting white and every
///   `state.fill_color == null` guard in color.yaml (sliders / hex /
///   colour bar disabled, Invert / Complement enabled) read a colour
///   (CPTRIAGE). `build_appstate_ctx` — the action-dispatch reader of the
///   same fact — has always mapped `None -> Null`, as do the reference
///   interpreter and JasSwift's StateStore; this is the panel-render
///   reader agreeing with them.
/// * `None` — no single value (a Mixed selection). Leave the caller's
///   existing value in place.
///
/// Shared by `build_live_state_map` (panel render) and
/// `build_tool_state_map` (the per-tool bridge) so both agree.
pub(crate) fn live_fill_stroke_values(
    st: &AppState,
) -> (Option<serde_json::Value>, Option<serde_json::Value>) {
    use crate::document::controller::{FillSummary, StrokeSummary};
    let (sel_fill_summary, sel_stroke_summary) = st.tab()
        .map(|t| (
            st.active_fill_summary(),
            crate::document::controller::selection_stroke_summary(t.model.document()),
        ))
        .unwrap_or((FillSummary::NoSelection, StrokeSummary::NoSelection));
    let hex = |r: f64, g: f64, b: f64| serde_json::Value::String(
        format!("#{:02x}{:02x}{:02x}",
            (r * 255.0).round() as u8, (g * 255.0).round() as u8,
            (b * 255.0).round() as u8));
    let none = serde_json::Value::Null;
    let fill_value: Option<serde_json::Value> = match sel_fill_summary {
        FillSummary::Uniform(Some(f)) => { let (r, g, b, _) = f.color.to_rgba(); Some(hex(r, g, b)) }
        FillSummary::Uniform(None) => Some(none.clone()),
        FillSummary::Mixed => None,
        FillSummary::NoSelection => Some(st.tab()
            .and_then(|t| t.model.default_fill)
            .or(st.app_default_fill)
            .map_or(none.clone(), |f| { let (r, g, b, _) = f.color.to_rgba(); hex(r, g, b) })),
    };
    let stroke_value: Option<serde_json::Value> = match sel_stroke_summary {
        StrokeSummary::Uniform(Some(s)) => { let (r, g, b, _) = s.color.to_rgba(); Some(hex(r, g, b)) }
        StrokeSummary::Uniform(None) => Some(none.clone()),
        StrokeSummary::Mixed => None,
        StrokeSummary::NoSelection => Some(st.tab()
            .and_then(|t| t.model.default_stroke)
            .or(st.app_default_stroke)
            .map_or(none, |s| { let (r, g, b, _) = s.color.to_rgba(); hex(r, g, b) })),
    };
    (fill_value, stroke_value)
}

/// The `state.fill_color` / `state.stroke_color` pair as a scope that has no
/// map to overlay onto sees them: `live_fill_stroke_values` composed with the
/// workspace `state.yaml` defaults, so the Mixed outcome (`None`) leaves the
/// DECLARED default standing instead of inventing a null.
///
/// That composition is exactly what `build_live_state_map` performs — it starts
/// from `state_defaults()` and overlays — so a caller that builds its `state`
/// namespace key-by-key (the action-dispatch ctx, `build_appstate_ctx`) gets the
/// same three outcomes from the same source rather than answering one fact its
/// own way. It used to answer from `st.app_default_fill` ALONE: with a
/// stroke-only shape SELECTED, `set_fill_type_solid`'s
/// `state.fill_color == null` guard read the app default's white and the click
/// silently did nothing, while JasSwift — whose action ctx has always been the
/// selection-aware map — painted the selection (COLORTIERS).
pub(crate) fn action_fill_stroke_values(
    st: &AppState,
) -> (serde_json::Value, serde_json::Value) {
    let (fill_value, stroke_value) = live_fill_stroke_values(st);
    let default_for = |key: &str| -> serde_json::Value {
        Workspace::load()
            .and_then(|w| w.state_defaults().get(key).cloned())
            .unwrap_or(serde_json::Value::Null)
    };
    (
        fill_value.unwrap_or_else(|| default_for("fill_color")),
        stroke_value.unwrap_or_else(|| default_for("stroke_color")),
    )
}

/// Lean app-state map for the per-tool bridge (`CanvasTool::sync_global_state`).
/// Carries only the global `state.*` keys a tool's commit-effects read —
/// the live fill/stroke (white `#ffffff` workspace default when nothing is
/// selected) plus the blob-brush tip params from the workspace defaults —
/// and deliberately omits the `_swatch_libraries` / `_doc_generation` /
/// `_layers_*` panel-render extras that `build_live_state_map` clones, since
/// this runs on the mousemove hot path. The tool side allowlists from this
/// map (see `BRIDGED_STATE_KEYS`).
pub(crate) fn build_tool_state_map(
    st: &AppState,
) -> serde_json::Map<String, serde_json::Value> {
    use serde_json::Value as J;
    let ws = Workspace::load();
    let defaults: serde_json::Map<String, serde_json::Value> = ws
        .map(|w| w.state_defaults().into_iter().collect())
        .unwrap_or_default();
    let mut m = serde_json::Map::new();
    // Base each bridged key on its workspace default (so fill_color
    // starts at #ffffff and blob_brush_* at 10/0/100/3/false), then
    // overlay the live fill/stroke below.
    for k in crate::tools::yaml_tool::BRIDGED_STATE_KEYS {
        if let Some(v) = defaults.get(*k) {
            m.insert((*k).to_string(), v.clone());
        }
    }
    if let Some(tab) = st.tab() {
        for k in crate::tools::yaml_tool::BRIDGED_STATE_KEYS {
            if let Some(v) = tab.state.get(*k) {
                m.insert((*k).to_string(), v.clone());
            }
        }
    }
    let (fill_value, stroke_value) = live_fill_stroke_values(st);
    if let Some(v) = fill_value {
        m.insert("fill_color".into(), v);
    }
    if let Some(v) = stroke_value {
        m.insert("stroke_color".into(), v);
    }
    // The Weight that a new shape takes; with no stroke, the panel's.
    let weight = st.tab().and_then(|t| t.model.default_stroke).or(st.app_default_stroke)
        .map_or(st.stroke_panel.weight, |s| s.width);
    m.insert("stroke_width".into(), serde_json::json!(weight));
    use crate::{interpreter::character_host::{NewTextLook, NEW_TEXT}, tools::tool::ToolKind};
    if matches!(st.active_tool, ToolKind::Type | ToolKind::TypeOnPath) {
        m.insert(NEW_TEXT.into(), NewTextLook::fields(&st.character_panel, &st.shown_character_values()));
    }
    m
}

/// The Magic Wand panel's content id.
pub(crate) const MAGIC_WAND_PANEL: &str = "magic_wand_panel_content";

/// Where a Magic Wand panel field lives: `state.magic_wand_<field>` of the
/// active document, the key the panel's `init:` binds it to and the tool reads.
pub(crate) fn magic_wand_global(field: &str) -> Option<String> {
    let ws = Workspace::load()?;
    crate::interpreter::widget_commit::mirrored_global(ws.panel(MAGIC_WAND_PANEL)?, field).map(str::to_string)
}

/// The Magic Wand panel's fields as they stand for the active document.
pub(crate) fn magic_wand_fields(st: &AppState) -> serde_json::Map<String, serde_json::Value> {
    let Some(ws) = Workspace::load() else { return Default::default() };
    let defaults = ws.state_defaults();
    ws.panel_state_defaults(MAGIC_WAND_PANEL).into_keys()
        .filter_map(|field| {
            let global = magic_wand_global(&field)?;
            let v = st.tab().and_then(|t| t.state.get(&global)).or_else(|| defaults.get(&global))?;
            Some((field, v.clone()))
        })
        .collect()
}

/// Build a minimal state subset for a panel's eval context.
/// Only includes the state keys the panel actually references,
/// so unrelated state changes don't invalidate the panel memo cache.
pub(crate) fn build_panel_state_subset(
    panel_name: &str,
    full_state: &serde_json::Map<String, serde_json::Value>,
) -> serde_json::Map<String, serde_json::Value> {
    let keys: &[&str] = match panel_name {
        // stroke_dashed / stroke_link_arrowhead_scale / stroke_profile_flipped
        // are read by the Dashed-Line / Link-scales / Flip-profile toggles'
        // `set: { stroke_X: "not state.stroke_X" }` effects. They MUST be
        // exposed live (see build_live_state_map) or the read is `not null`
        // and the toggle latches on. See DASHFIX / stroke.yaml Row 5.
        "stroke" => &[
            "stroke_width", "stroke_color",
            "stroke_dashed", "stroke_link_arrowhead_scale",
            "stroke_profile_flipped",
        ],
        "color" | "swatches" => &["fill_color", "stroke_color", "fill_on_top"],
        // Its switches write `not state.magic_wand_<field>`.
        "magic_wand" => &[
            "magic_wand_fill_color", "magic_wand_fill_tolerance",
            "magic_wand_stroke_color", "magic_wand_stroke_tolerance",
            "magic_wand_stroke_weight", "magic_wand_stroke_weight_tolerance",
            "magic_wand_opacity", "magic_wand_opacity_tolerance",
            "magic_wand_blending_mode",
        ],
        "layers" => &["_doc_generation", "_layers_renaming", "_layers_collapsed_count", "_layers_panel_sel_count", "_layers_panel_selection", "_layers_drag_target", "_layers_context_menu", "_layers_search_query", "_layers_isolation_depth", "_layers_type_filter_count", "_layers_filter_open"],
        "artboards" => &["fill_color", "stroke_color", "fill_on_top", "_row_drag_place"],
        _ => &["fill_color", "stroke_color", "fill_on_top"],
    };
    let mut m = serde_json::Map::new();
    for &k in keys {
        if let Some(v) = full_state.get(k) {
            m.insert(k.into(), v.clone());
        }
    }
    m
}

// ---------------------------------------------------------------------------
// DragState — shared drag signals, provided via context
// ---------------------------------------------------------------------------

/// Shared drag-and-drop signals used by dock panels and the main app shell.
#[derive(Clone, Copy)]
pub(crate) struct DragState {
    pub drag_source: Signal<Option<DragPayload>>,
    pub drop_target: Signal<Option<DropTarget>>,
    pub was_dropped: Signal<bool>,
    pub last_drag_pos: Signal<(f64, f64)>,
    pub title_drag: Signal<Option<(DockId, f64, f64)>>,
    /// Bumped by `layout_act`, which a title drag moves a floating dock
    /// through and which does NOT bump `revision` (the 04-15 split for drag
    /// performance). `FloatingDocksView` reads it, or a dragged floating dock
    /// stays put until something else re-renders it (row 118, measured 11-13).
    pub layout_revision: Signal<u64>,
}

/// Whether a panel with this spec reads `key` of the document view: it names
/// the key, or (for `top_level_layers`) it calls `element_at(...)`, which reads
/// that key without the spec spelling it (row 577).
fn panel_needs_document_key(spec: &str, key: &str) -> bool {
    spec.contains(key) || (key == "top_level_layers" && spec.contains("element_at("))
}

/// The document view a panel reads: all of it but the keys that hold every
/// element of the document, which only a panel whose spec needs them gets
/// (`panel_needs_document_key`). An action builds its own scope
/// (`build_appstate_ctx`) and has them always.
fn document_view_for(content_id: &str, ws: &Workspace, view: &serde_json::Value) -> serde_json::Value {
    const OF_EVERY_ELEMENT: &[&str] = &["element_tree", "top_level_layers", "element_selection"];
    thread_local! {
        static UNNAMED: RefCell<std::collections::HashMap<String, Vec<&'static str>>> = RefCell::new(std::collections::HashMap::new());
    }
    let Some(keys) = view.as_object() else { return view.clone() };
    UNNAMED.with(|u| {
        let mut u = u.borrow_mut();
        let left_out = u.entry(content_id.to_string()).or_insert_with(|| {
            let spec = ws.panel(content_id).map(|p| p.to_string()).unwrap_or_default();
            OF_EVERY_ELEMENT
                .iter()
                .copied()
                .filter(|k| !panel_needs_document_key(&spec, k))
                .collect()
        });
        keys.iter().filter(|(k, _)| !left_out.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
    })
}

/// The evaluation context a panel BODY renders with, and so the one its click
/// handlers capture: the panel's declared defaults, the live overrides that
/// belong to it, then the generic per-panel table (freshest), plus the state
/// subset, the active document, theme colours, the data lists and the
/// selection predicates. Extracted 2026-09-26 from `build_dock_groups` so a
/// test can drive a body click with the context the app really builds, rather
/// than a hand-kept copy of it.
pub(crate) fn panel_body_eval_ctx(
    content_id: &str,
    ws: &Workspace,
    live_panel_overrides: &serde_json::Map<String, serde_json::Value>,
    panel_state_table: &std::collections::HashMap<String, serde_json::Map<String, serde_json::Value>>,
    live_state_map: &serde_json::Map<String, serde_json::Value>,
    selection_preds: &serde_json::Map<String, serde_json::Value>,
    active_doc_view: &serde_json::Value,
    appearance: Option<&str>,
) -> serde_json::Value {
    let mut panel_map: serde_json::Map<String, serde_json::Value> = ws.panel_state_defaults(content_id).into_iter().collect();
    // Apply live overrides only for relevant panels
    let panel_name = content_id.strip_suffix("_panel_content").unwrap_or("");
    // SwatchesPanelState mirror keys (build_live_panel_overrides)
    // use bare names that collide with the Brushes panel's own
    // state (selected_library / open_libraries / thumbnail_size).
    // They reflect the live SWATCHES state, so applying them to
    // any other panel clobbers its defaults — e.g. Brushes'
    // open_libraries becomes the swatches' web_colors library,
    // which is absent from data.brush_libraries and blanks the
    // panel. Scope them to the swatches panel.
    const SWATCHES_OWNED: &[&str] = &[
        "selected_swatches", "selected_library",
        "open_libraries", "thumbnail_size",
    ];
    for (k, v) in live_panel_overrides {
        // Color overrides: mode, h, s, b, r, g, bl, c, m, y, k, hex
        // Stroke overrides: weight, cap, join, miter_limit, etc.
        if panel_name != "swatches" && SWATCHES_OWNED.contains(&k.as_str()) {
            continue;
        }
        // Only apply if key exists in this panel's state defaults
        if panel_map.contains_key(k) {
            panel_map.insert(k.clone(), v.clone());
        }
    }
    // The GENERIC per-panel table, last: it is keyed by
    // this panel's own content id and holds only keys a
    // `set_panel_state` naming this panel has written,
    // so it is the freshest answer for every key it
    // carries. Without this the Brushes menu's check
    // marks would follow the user while the panel BODY
    // they describe kept rendering the declared default
    // — the same divergence, one layer down.
    if let Some(stored) = panel_state_table.get(content_id) {
        for (k, v) in stored {
            panel_map.insert(k.clone(), v.clone());
        }
    }
    if content_id == crate::interpreter::gradient_host::GRADIENT_PANEL {
        crate::interpreter::gradient_host::show_chosen_stop(&mut panel_map);
    }
    // Build a minimal state map containing only the keys this
    // panel references. This prevents unrelated state changes
    // (e.g. active_tool) from invalidating the panel memo cache.
    let panel_state = build_panel_state_subset(panel_name, live_state_map);
    let mut eval_map = serde_json::Map::new();
    eval_map.insert("state".into(), serde_json::Value::Object(panel_state));
    eval_map.insert("panel".into(), serde_json::Value::Object(panel_map));
    eval_map.insert("active_document".into(), document_view_for(content_id, ws, active_doc_view));
    // Expose the active appearance's colours overlaid over base as theme.colors
    // so YAML expressions like {{theme.colors.text}} and {{theme.colors.selection}}
    // resolve in panel bindings.
    let theme_colors = ws.theme_colors(appearance);
    eval_map.insert("theme".into(), serde_json::json!({"colors": theme_colors}));
    eval_map.insert("icons".into(), serde_json::json!({}));
    eval_map.insert("data".into(), serde_json::json!({
        "swatch_libraries": live_state_map.get("_swatch_libraries")
            .cloned().unwrap_or(serde_json::Value::Null),
        "brush_libraries": live_state_map.get("_brush_libraries")
            .cloned().unwrap_or(serde_json::Value::Null),
        // The Gradient preset strip's libraries: the app tier
        // (`AppState::gradient_libraries`, design 2026-11-17 §1).
        "gradient_libraries": live_state_map.get("_gradient_libraries")
            .cloned().unwrap_or(serde_json::Value::Null),
        "concepts": crate::interpreter::workspace::concepts_list(),
        "_doc_generation": live_state_map.get("_doc_generation")
            .cloned().unwrap_or(serde_json::Value::Null)
    }));
    // OPACITY.md § States predicates at top level so
    // yaml expressions like `enabled_when:
    // "selection_has_mask"` and `bind.disabled:
    // "!selection_has_mask"` resolve uniformly.
    for (k, v) in selection_preds {
        eval_map.insert(k.clone(), v.clone());
    }
    serde_json::Value::Object(eval_map)
}

/// The per-panel table the panel bodies read LAST, with the Gradient panel's
/// selection-derived fields laid over its own entry, so they beat a stale
/// `set_panel_state` write the way `panel_scope::engine_scope` lets them beat
/// the engine's store. `grad_dither_checkbox` writes `dither` there, and a
/// boolean writes the negation of what it reads (W2b-7). Nothing selected, or
/// a mixed selection, lays nothing, so the table stands.
pub(crate) fn live_panel_state_table(st: &AppState)
    -> std::collections::HashMap<String, serde_json::Map<String, serde_json::Value>> {
    use crate::interpreter::gradient_host::{self, GRADIENT_PANEL};
    let mut table = st.panel_state.clone();
    if let Some(tab) = st.tab() {
        let live = gradient_host::live_values(tab.model.document(), st.fill_on_top);
        if !live.is_empty() {
            table.entry(GRADIENT_PANEL.to_string()).or_default().extend(live);
        }
    }
    // The panel struct is the web's slider store (`gradient_slider_gesture`):
    // its selected stop and midpoint are what the keys act on, so they stand
    // always, and while a gesture stands its stops are the preview and stand
    // over the selection's until the release commits them, as the engine
    // scope lets the store's stand (`panel_scope::engine_scope`).
    let gp = &st.gradient_panel;
    let entry = table.entry(GRADIENT_PANEL.to_string()).or_default();
    entry.insert("selected_stop_index".into(), gp.selected_stop_index.into());
    entry.insert("selected_midpoint_index".into(), gp.selected_midpoint_index.into());
    if !gp.press.is_null() {
        entry.insert("stops".into(), gradient_host::stops_to_json(&gp.stops));
    }
    // Row 210 (the web twin of the Mac's `modelHeldPanelState`): the Layers
    // isolation stack is MODEL-held (each tab's `Model::isolation_stack`, the
    // store every pusher and popper writes), never this table. Without this
    // the body's render scope read the declared default `[]` in isolation, so
    // `lp_breadcrumb`'s `visible` was false and the declared breadcrumb never
    // drew. Path markers, the form `build_appstate_ctx` gives an action.
    let isolation: Vec<serde_json::Value> = st.isolation_stack().iter()
        .map(|p| serde_json::json!({ "__path__": p.iter().map(|&i| i as u64).collect::<Vec<_>>() }))
        .collect();
    table.entry(MAGIC_WAND_PANEL.to_string()).or_default().extend(magic_wand_fields(st));
    table.entry(LAYERS_PANEL.to_string()).or_default()
        .insert("isolation_stack".into(), serde_json::Value::Array(isolation));
    table
}

/// The Layers panel's content id.
const LAYERS_PANEL: &str = "layers_panel_content";

/// [`panel_body_eval_ctx`] with its inputs read from `st`, as the dock reads
/// them before rendering.
pub(crate) fn panel_body_eval_ctx_for(st: &AppState, content_id: &str) -> Option<serde_json::Value> {
    let ws = Workspace::load()?;
    Some(panel_body_eval_ctx(
        content_id,
        &ws,
        &build_live_panel_overrides(st),
        &live_panel_state_table(st),
        &build_live_state_map(st),
        &build_selection_predicates(st),
        &crate::interpreter::renderer::build_active_document_view(st),
        Some(st.workspace_layout.appearance.as_str()),
    ))
}

// ---------------------------------------------------------------------------
// build_dock_groups — reusable renderer for a list of PanelGroups
// ---------------------------------------------------------------------------

/// Build panel group nodes for a given dock.  Reused for anchored and
/// floating docks.
pub(crate) fn build_dock_groups(
    dock_id: DockId,
    groups: &[PanelGroup],
    act: &Rc<RefCell<dyn FnMut(Box<dyn FnOnce(&mut AppState)>)>>,
    mut drag_source: Signal<Option<DragPayload>>,
    mut drop_target_sig: Signal<Option<DropTarget>>,
    mut was_dropped: Signal<bool>,
    mut last_drag_pos: Signal<(f64, f64)>,
    mut panel_menu_open: Signal<Option<PanelMenuOpen>>,
    mut menu_bar_open: Signal<Option<String>>,
    live_panel_overrides: &serde_json::Map<String, serde_json::Value>,
    // The GENERIC per-panel state table (`AppState::panel_state`), keyed by
    // panel content id. Unlike `live_panel_overrides` — one flat map of live
    // values whose keys have to be scoped by hand to stop one panel's
    // `thumbnail_size` reaching another's — this is already per panel, which
    // is the whole reason it exists.
    panel_state_table: &std::collections::HashMap<String, serde_json::Map<String, serde_json::Value>>,
    live_state_map: &serde_json::Map<String, serde_json::Value>,
    selection_preds: &serde_json::Map<String, serde_json::Value>,
    active_doc_view: &serde_json::Value,
    appearance: &str,
) -> Vec<Result<VNode, RenderError>> {
    let did = dock_id;
    // peek() reads drag_source / drop_target_sig without subscribing
    // the dock_panel render to them. Subscribing causes a full
    // dock_panel re-render mid-drag (when ondragstart writes the
    // signal), which destroys the source DOM element and kills the
    // browser's drag operation — dragend / drop / mouseup never
    // fire and the panel can't be detached. Drop-target visualization
    // (carets, highlights) is sacrificed but the drag actually works.
    let cur_drag = drag_source.peek().clone();
    let cur_drop = drop_target_sig.peek().clone();

    groups.iter().enumerate().map(|(gi, group)| {
        let act_tabs = act.clone();
        let act_chevron = act.clone();
        let act_drop = act.clone();
        let group_collapsed = group.collapsed;

        // The tab drop caret is the overlay's (`DockDropOverlay`, row 124): the
        // tree reads the drag signals with `peek()` and does not re-render mid-drag,
        // so an in-bar caret here never drew, and if anything did re-render the tree
        // it would shift the tabs under the pointer (row 134).
        // Tab bar buttons — each tab is individually draggable
        let tab_nodes: Vec<Result<VNode, RenderError>> = group.panels.iter().enumerate().flat_map(|(pi, &kind)| {
            let act_click = act_tabs.clone();
            let label = crate::panels::panel_label(kind);
            let is_active = pi == group.active;
            let bg = if is_active { THEME_BG_TAB } else { THEME_BG_TAB_INACTIVE };
            let border_bottom = if is_active { format!("2px solid {THEME_BG_TAB}") } else { format!("2px solid {THEME_BORDER}") };
            let font_weight = if is_active { "bold" } else { "normal" };
            let outline = "";

            let mut nodes: Vec<Result<VNode, RenderError>> = Vec::new();
            // The tab's DOM id derives from the panel's YAML content id,
            // as the Mac tab's accessibility identifier does (test_hook.rs).
            let tab_id = crate::workspace::test_hook::tab_dom_id(panel_kind_to_content_id(kind));
            #[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
            let tab_id_drop = tab_id.clone(); // the dragover's rect lookup (row 131)
            // Row 358 (layout.yaml dock_view): the tab is a button to the
            // keyboard too. It sits in the Tab order, Enter or Space clicks it
            // by its id (the key stays the tab's, never the canvas's Space),
            // and a screen reader reads a button named by the panel's label,
            // not the label plus the close mark. GUIEYES `dock_tabs_keyboard`.
            let tab_keys = crate::interpreter::renderer::activate_on_enter_or_space(tab_id.clone());
            nodes.push(rsx! {
                div {
                    key: "dock-tab-{gi}-{pi}",
                    id: "{tab_id}",
                    class: "jas-focusable",
                    tabindex: "0",
                    role: "button",
                    "aria-label": "{label}",
                    onkeydown: tab_keys,
                    style: "{tab_style(font_weight, bg, &border_bottom, outline)}",
                    draggable: "true",
                    ondragstart: move |evt: Event<DragData>| {
                        evt.stop_propagation();
                        drag_source.set(Some(DragPayload::Panel(PanelAddr {
                            group: GroupAddr { dock_id: did, group_idx: gi },
                            panel_idx: pi,
                        })));
                        was_dropped.set(false);
                    },
                    // ondragend is handled at the app-level container
                    // (see app.rs). The dock_panel re-renders mid-drag
                    // when drag_source changes, destroying this div
                    // before release; a handler bound here would never
                    // fire. The bubbled event reaches the always-
                    // mounted app root reliably.
                    ondragover: move |evt: Event<DragData>| {
                        evt.prevent_default();
                        evt.stop_propagation();
                        let coords = evt.data().page_coordinates();
                        last_drag_pos.set((coords.x, coords.y));
                        // Left half → insert before this tab; right half → insert after,
                        // split at the tab's own midpoint (row 131). The offset is read
                        // against the TAB's rect, not the event target's, which can be a
                        // child (the close button).
                        #[cfg(target_arch = "wasm32")]
                        let (x, width) = {
                            let c = evt.data().client_coordinates();
                            web_sys::window()
                                .and_then(|w| w.document())
                                .and_then(|d| d.get_element_by_id(&tab_id_drop))
                                .map(|el| { let r = el.get_bounding_client_rect(); (c.x - r.left(), r.width()) })
                                .unwrap_or((evt.data().element_coordinates().x, 60.0))
                        };
                        // No DOM off the web, where no drag event arrives; the old 30 px half.
                        #[cfg(not(target_arch = "wasm32"))]
                        let (x, width) = (evt.data().element_coordinates().x, 60.0);
                        let idx = tab_drop_slot(pi, x, width);
                        drop_target_sig.set(Some(DropTarget::TabBar {
                            group: GroupAddr { dock_id: did, group_idx: gi },
                            index: idx,
                        }));
                    },
                    onclick: move |_| {
                        (act_click.borrow_mut())(Box::new(move |st: &mut AppState| {
                            crate::workspace::layout_apply::layout_apply(
                                &mut st.workspace_layout,
                                &crate::workspace::layout_apply::op_set_active_panel(PanelAddr {
                                    group: GroupAddr { dock_id: did, group_idx: gi },
                                    panel_idx: pi,
                                }),
                            );
                        }));
                    },
                    span { style: "{tab_label_style()}", "{label}" }
                    // Close button
                    {
                        let act_close = act_click.clone();
                        rsx! {
                            span {
                                style: "{tab_close_style()}",
                                onclick: move |evt: Event<MouseData>| {
                                    evt.stop_propagation();
                                    (act_close.borrow_mut())(Box::new(move |st: &mut AppState| {
                                        crate::workspace::layout_apply::layout_apply(
                                            &mut st.workspace_layout,
                                            &crate::workspace::layout_apply::op_close_panel(PanelAddr {
                                                group: GroupAddr { dock_id: did, group_idx: gi },
                                                panel_idx: pi,
                                            }),
                                        );
                                    }));
                                },
                                "\u{00d7}"
                            }
                        }
                    }
                }
            });
            nodes
        }).collect();

        // Chevron points the way the panel will move on click: when
        // collapsed it points back toward the canvas (« — click to
        // expand inward); when expanded it points toward the dock
        // edge (» — click to collapse outward). Assumes right-side
        // dock placement, which is where panel groups live by default.
        let chevron = if group_collapsed { "\u{00AB}" } else { "\u{00BB}" };
        let body_label = group.active_panel()
            .map(crate::panels::panel_label)
            .unwrap_or_default();
        // Pre-compute active panel info for hamburger menu button
        let active_panel_info = group.active_panel().map(|kind| (kind, group.active));

        // Highlight tab bar when it's a TabBar drop target
        let tab_bar_drop = cur_drag.is_some()
            && matches!(cur_drop, Some(DropTarget::TabBar { group, .. }) if group == GroupAddr { dock_id: did, group_idx: gi });
        let tab_bar_border = if tab_bar_drop { format!("2px solid {THEME_ACCENT}") } else { format!("1px solid {THEME_BORDER}") };

        let group_dom_id = crate::workspace::test_hook::dock_group_dom_id(did.0, gi);
        #[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
        let group_dom_id_drop = group_dom_id.clone(); // the dragover's rect lookup (row 132)

        rsx! {
            div {
                key: "dock-group-{did:?}-{gi}",
                id: "{group_dom_id}",
                style: "border-bottom-width:1px; border-bottom-style:solid; border-bottom-color:{THEME_BORDER};",
                ondragover: move |evt: Event<DragData>| {
                    evt.prevent_default();
                    let coords = evt.data().page_coordinates();
                    last_drag_pos.set((coords.x, coords.y));
                    // The side is read against the GROUP's own rect (row 132), not
                    // the event target's: the target is whichever body widget is
                    // under the pointer.
                    #[cfg(target_arch = "wasm32")]
                    let (y, height) = {
                        let c = evt.data().client_coordinates();
                        web_sys::window()
                            .and_then(|w| w.document())
                            .and_then(|d| d.get_element_by_id(&group_dom_id_drop))
                            .map(|el| { let r = el.get_bounding_client_rect(); (c.y - r.top(), r.height()) })
                            .unwrap_or((evt.data().element_coordinates().y, 60.0))
                    };
                    // No DOM off the web, where no drag event arrives; the old 30 px split.
                    #[cfg(not(target_arch = "wasm32"))]
                    let (y, height) = (evt.data().element_coordinates().y, 60.0);
                    drop_target_sig.set(Some(DropTarget::GroupSlot { dock_id: did, group_idx: group_body_slot(gi, y, height) }));
                },
                ondrop: move |evt: Event<DragData>| {
                    evt.prevent_default();
                    was_dropped.set(true);
                    let src = drag_source();
                    let tgt = drop_target_sig();
                    if let (Some(src), Some(tgt)) = (src, tgt) {
                        (act_drop.borrow_mut())(Box::new(move |st: &mut AppState| {
                            match (src, tgt) {
                                (DragPayload::Group(from), DropTarget::GroupSlot { dock_id: to_dock, group_idx: to_idx }) => {
                                    if from.dock_id == to_dock {
                                        // The slot is converted to the post-removal index,
                                        // so the group lands at the bar (row 133).
                                        st.workspace_layout.move_group_within_dock(to_dock, from.group_idx, group_slot_drop_index(from, to_dock, to_idx));
                                    } else {
                                        st.workspace_layout.move_group_to_dock(from, to_dock, to_idx);
                                    }
                                }
                                (DragPayload::Panel(from), DropTarget::GroupSlot { dock_id: to_dock, group_idx: to_idx }) => {
                                    st.workspace_layout.insert_panel_as_new_group(from, to_dock, to_idx);
                                }
                                (DragPayload::Group(from), DropTarget::TabBar { group: to_group, .. }) => {
                                    st.workspace_layout.move_group_to_dock(from, to_group.dock_id, to_group.group_idx);
                                }
                                (DragPayload::Panel(from), DropTarget::TabBar { group: to_group, index: to_idx }) => {
                                    if from.group == to_group {
                                        // Same group: reorder. The slot is converted to the
                                        // post-removal index, so the panel lands at the caret (row 130).
                                        let to = crate::workspace::layout_apply::reorder_to_for_drop_slot(from.panel_idx, to_idx);
                                        crate::workspace::layout_apply::layout_apply(
                                            &mut st.workspace_layout,
                                            &crate::workspace::layout_apply::op_reorder_panel(to_group, from.panel_idx, to),
                                        );
                                    } else {
                                        crate::workspace::layout_apply::layout_apply(
                                            &mut st.workspace_layout,
                                            // The hovered position (row 128): the panel lands where
                                            // the overlay's caret was drawn.
                                            &crate::workspace::layout_apply::op_move_panel_to_group_at(from, to_group, to_idx),
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }));
                    }
                    drag_source.set(None);
                    drop_target_sig.set(None);
                },


                // Tab bar with grip handle
                {let panel_count = group.panels.len();
                rsx! { div {
                    style: "{tab_bar_style(&tab_bar_border)}",
                    ondragover: move |evt: Event<DragData>| {
                        evt.prevent_default();
                        evt.stop_propagation();
                        let coords = evt.data().page_coordinates();
                        last_drag_pos.set((coords.x, coords.y));
                        drop_target_sig.set(Some(DropTarget::TabBar { group: GroupAddr { dock_id: did, group_idx: gi }, index: panel_count }));
                    },

                    // Grip handle for dragging the whole group
                    div {
                        style: "{tab_bar_grip_style()}",
                        draggable: "true",
                        ondragstart: move |evt: Event<DragData>| {
                            evt.stop_propagation();
                            drag_source.set(Some(DragPayload::Group(GroupAddr {
                                dock_id: did,
                                group_idx: gi,
                            })));
                            was_dropped.set(false);
                        },
                        // ondragend handled at app-level (see app.rs)
                        // — same re-render-destroys-source rationale
                        // as the panel-tab grip above.
                        "\u{2801}\u{2801}"
                    }

                    for tab in tab_nodes {
                        {tab}
                    }

                    div {
                        style: "{tab_bar_chevron_style()}",
                        onclick: {
                            let act = act_chevron.clone();
                            move |_| {
                                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                    crate::workspace::layout_apply::layout_apply(
                                        &mut st.workspace_layout,
                                        &crate::workspace::layout_apply::op_toggle_group_collapsed(GroupAddr {
                                            dock_id: did,
                                            group_idx: gi,
                                        }),
                                    );
                                }));
                            }
                        },
                        "{chevron}"
                    }

                    // Hamburger menu button — hidden when collapsed
                    if !group_collapsed && active_panel_info.is_some() {
                        {
                            let (active_kind, active_idx) = active_panel_info.unwrap();
                            // Row 291: the identity a level-2 driver presses.
                            let menu_dom_id = crate::workspace::test_hook::panel_menu_dom_id(
                                panel_kind_to_content_id(active_kind));
                            rsx! {
                                div {
                                    id: "{menu_dom_id}",
                                    style: "{tab_bar_menu_style()}",
                                    onmousedown: move |evt: Event<MouseData>| {
                                        evt.stop_propagation();
                                        let coords = evt.data().page_coordinates();
                                        let addr = PanelAddr {
                                            group: GroupAddr { dock_id: did, group_idx: gi },
                                            panel_idx: active_idx,
                                        };
                                        panel_menu_open.set(Some(PanelMenuOpen {
                                            kind: active_kind,
                                            addr,
                                            x: coords.x,
                                            y: coords.y,
                                            only: None,
                                        }));
                                        menu_bar_open.set(None);
                                    },
                                    "\u{2261}" // ≡
                                }
                            }
                        }
                    }
                } } } // close tab bar div, rsx!, let

                if !group_collapsed {
                    {
                        let panel_body: Option<(&'static str, serde_json::Value, serde_json::Value)> = group.active_panel().and_then(|kind| {
                            let content_id = panel_kind_to_content_id(kind);
                            let ws = Workspace::load()?;
                            // Pass the whole panel object (type: panel, id, content)
                            // so render_el dispatches to render_panel — which sets
                            // RenderCtx.panel_kind from the panel id. Without this,
                            // widget writes inside the panel fall through to the
                            // Stroke/None branch (stroke state writes silently
                            // discard non-stroke fields like font_family).
                            let content = ws.panel(content_id)?.clone();
                            let eval_ctx = panel_body_eval_ctx(
                                content_id, &ws, live_panel_overrides, panel_state_table,
                                live_state_map, selection_preds, active_doc_view, Some(appearance));
                            Some((content_id, content, eval_ctx))
                        });
                        if let Some((content_id, content, eval_ctx)) = panel_body {
                            // Explicit dark background on the panel
                            // body wrapper. Without this, areas without
                            // an explicit background (e.g. the
                            // <details>/<summary> disclosure containing
                            // the Swatches grid) render transparent and
                            // show the canvas through when the dock is
                            // floating.
                            // The body's DOM id is the panel's YAML content id, as
                            // on the Mac (AXIdentifier) and WinUI (AutomationId).
                            // A panel with keys of its own takes the focus from a
                            // click in it, and is no Tab stop.
                            let takes_keys = content.get("keyboard").is_some();
                            rsx! {
                                div {
                                    id: "{content_id}",
                                    style: "background-color:{THEME_BG};outline:none;",
                                    tabindex: takes_keys.then_some("-1"),
                                    onkeydown: move |evt: Event<KeyboardData>| if takes_keys {
                                        crate::interpreter::renderer::panel_body_keydown(
                                            &evt, content_id,
                                            &consume_context::<crate::workspace::app_state::AppHandle>(),
                                            consume_context::<crate::interpreter::dialog_view::DialogCtx>().0,
                                            consume_context::<Signal<u64>>());
                                    },
                                    crate::interpreter::renderer::MemoYamlElement {
                                        el: content,
                                        ctx: eval_ctx.into(),
                                    }
                                }
                            }
                        } else {
                            rsx! {
                                div {
                                    style: "padding:12px; min-height:60px; color:{THEME_TEXT_BODY}; font-size:12px;",
                                    "{body_label}"
                                }
                            }
                        }
                    }
                }

            }
        }
    }).collect()
}

// ---------------------------------------------------------------------------
// DockGroupsView — anchored dock content
// ---------------------------------------------------------------------------

/// Renders the panel groups for the anchored dock at `edge`.
///
/// When the dock is collapsed, shows icon buttons for each panel.
/// When expanded, renders full tabbed groups via [`build_dock_groups`].
/// A `Bottom` dock lays its groups out left to right in equal shares of the
/// row (WORKSPACE.md §"Anchored Docks by Edge", rule 6); `Left` and `Right`
/// stack them top to bottom.
#[component]
pub(crate) fn DockGroupsView(edge: DockEdge) -> Element {
    let act = use_context::<Act>();
    let app = use_context::<Rc<RefCell<AppState>>>();
    let ds = use_context::<DragState>();
    let pms = use_context::<PanelMenuState>();
    let mbs = use_context::<MenuBarState>();
    // Subscribe to revision so we re-render when state changes.
    let revision = use_context::<Signal<u64>>();
    let _ = revision();

    // Extract everything we need from AppState, then drop the borrow
    // so child components can borrow it.
    let (right_dock_snapshot, live_panel_overrides, panel_state_table,
         live_state_map, selection_preds, active_doc_view, active_appearance) = {
        let st = app.borrow();
        let dock = st.workspace_layout.anchored_dock(edge).cloned();
        let panel_ov = build_live_panel_overrides(&st);
        let panel_table = live_panel_state_table(&st);
        let state_map = build_live_state_map(&st);
        let preds = build_selection_predicates(&st);
        let active_doc = crate::interpreter::renderer::build_active_document_view(&st);
        let app_name = st.workspace_layout.appearance.clone();
        (dock, panel_ov, panel_table, state_map, preds, active_doc, app_name)
    };

    let nodes: Vec<Result<VNode, RenderError>> = match right_dock_snapshot.as_ref() {
        None => vec![],
        Some(dock) if dock.collapsed => {
            let act_dock = act.0.clone();
            let did = dock.id;
            dock.groups.iter().enumerate().flat_map(|(gi, group)| {
                let act_inner = act_dock.clone();
                group.panels.iter().enumerate().map(move |(pi, &kind)| {
                    let act = act_inner.clone();
                    let label = crate::panels::panel_label(kind);
                    let first_char: String = label.chars().take(1).collect();
                    rsx! {
                        div {
                            key: "dock-icon-{gi}-{pi}",
                            style: "width:28px; height:28px; margin:2px auto; background-color:{THEME_BG_TAB}; border-radius:3px; display:flex; align-items:center; justify-content:center; cursor:pointer; font-size:12px; font-weight:bold; color:{THEME_TEXT};",
                            title: "{label}",
                            onclick: move |_| {
                                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                    st.workspace_layout.toggle_dock_collapsed(did);
                                    crate::workspace::layout_apply::layout_apply(
                                        &mut st.workspace_layout,
                                        &crate::workspace::layout_apply::op_set_active_panel(PanelAddr {
                                            group: GroupAddr { dock_id: did, group_idx: gi },
                                            panel_idx: pi,
                                        }),
                                    );
                                }));
                            },
                            "{first_char}"
                        }
                    }
                })
            }).collect()
        }
        Some(dock) => {
            build_dock_groups(
                dock.id,
                &dock.groups,
                &act.0,
                ds.drag_source,
                ds.drop_target,
                ds.was_dropped,
                ds.last_drag_pos,
                pms.open,
                mbs.open_menu,
                &live_panel_overrides,
                &panel_state_table,
                &live_state_map,
                &selection_preds,
                &active_doc_view,
                &active_appearance,
            )
        }
    };

    // (borrow already dropped above)

    // Rule 6: a Bottom row gives each group an equal share; a group's
    // `height` does not apply in a row.
    if edge == DockEdge::Bottom {
        return rsx! {
            for (i, node) in nodes.into_iter().enumerate() {
                div {
                    key: "bottom-group-{i}",
                    style: "flex:1 1 0; min-width:0; overflow-y:auto;",
                    {node}
                }
            }
        };
    }

    rsx! {
        for node in nodes {
            {node}
        }
    }
}

// ---------------------------------------------------------------------------
// DockDropOverlay — the dock's drop feedback, drawn OUTSIDE the dock tree
// ---------------------------------------------------------------------------

/// A drop-feedback rectangle in the pane area's frame: `(x, y, w, h)`.
pub(crate) type FeedbackRect = (f64, f64, f64, f64);

// The tab bar's styles (WORKSPACE.md "A Group's Tab Bar"), as functions so the
// layout law can be tested without a browser.

/// The row: grip, tabs, chevron, menu button.
pub(crate) fn tab_bar_style(border_bottom: &str) -> String {
    format!("display:flex; background-color:{THEME_BG_DARK}; border-bottom:{border_bottom}; align-items:center; overflow-x:hidden; overflow-y:hidden; min-height:24px; min-width:0;")
}

/// The grip that drags the whole group.
pub(crate) fn tab_bar_grip_style() -> String {
    format!("padding:2px 4px; cursor:grab; color:{THEME_TEXT_HINT}; font-size:10px; user-select:none; flex-shrink:0;")
}

/// One panel's tab.
pub(crate) fn tab_style(font_weight: &str, bg: &str, border_bottom: &str, outline: &str) -> String {
    format!("display:flex; align-items:center; flex-shrink:1; min-width:0; padding:3px 8px; cursor:pointer; font-size:11px; color:{THEME_TEXT}; font-weight:{font_weight}; background:{bg}; border-bottom:{border_bottom}; user-select:none; {outline}")
}

/// A tab's label, inside the tab.
pub(crate) fn tab_label_style() -> String {
    "overflow:hidden; text-overflow:ellipsis; white-space:nowrap; min-width:0;".to_string()
}

/// A tab's close mark, after its label.
pub(crate) fn tab_close_style() -> String {
    format!("margin-left:4px; color:{THEME_TEXT_BODY}; cursor:pointer; font-size:10px; line-height:1; flex-shrink:0;")
}

/// The collapse chevron, pushed to the right end.
pub(crate) fn tab_bar_chevron_style() -> String {
    format!("margin-left:auto; padding:3px 6px; cursor:pointer; font-size:18px; color:{THEME_TEXT_BUTTON}; user-select:none; line-height:1; flex-shrink:0;")
}

/// The panel menu button.
pub(crate) fn tab_bar_menu_style() -> String {
    format!("padding:3px 6px; cursor:pointer; font-size:18px; color:{THEME_TEXT_BUTTON}; user-select:none; line-height:1; flex-shrink:0;")
}

/// Where a group-slot bar goes (STATUS-jas row 124). `rect_of(g)` is group
/// `g`'s rectangle in the dock, `None` past its last group. A slot at an
/// existing group draws a 3px bar on that group's TOP edge; the slot past the
/// end draws it on the last group's BOTTOM edge; a dock with no groups draws
/// nothing.
pub(crate) fn slot_bar(rect_of: impl Fn(usize) -> Option<FeedbackRect>, group_idx: usize) -> Option<FeedbackRect> {
    if let Some((x, y, w, _)) = rect_of(group_idx) {
        return Some((x, y, w, 3.0));
    }
    let prev = group_idx.checked_sub(1)?;
    let (x, y, w, h) = rect_of(prev)?;
    Some((x, y + h - 3.0, w, 3.0))
}

/// Where a tab-bar caret goes (row 127): `rect_of(i)` is tab `i`'s rectangle,
/// `None` past the last tab. An index at an existing tab draws a 3px caret on
/// that tab's LEFT edge; the index past the end draws it on the last tab's
/// RIGHT edge; a group with no tabs draws nothing.
/// The `to` for a whole group dragged from `from` and dropped at dock `slot`
/// of `to_dock` (a gap between groups, counted with the dragged group still in
/// place). Within its own dock the move takes an index AFTER the group is
/// removed, so a slot past it drops by one; into another dock the slot is the
/// index. WORKSPACE.md "Moving a Panel to Another Group"; row 133.
pub(crate) fn group_slot_drop_index(from: GroupAddr, to_dock: DockId, slot: usize) -> usize {
    if from.dock_id == to_dock {
        crate::workspace::layout_apply::reorder_to_for_drop_slot(from.group_idx, slot)
    } else {
        slot
    }
}

/// The dock slot for a new group made by a drop on group `group_idx`'s body
/// at `y` px below the GROUP's top edge, the group being `height` px tall:
/// above the group in its upper half, below it from the midpoint on
/// (WORKSPACE.md "Moving a Panel to Another Group"; row 132). The twin of
/// Swift's `dockGroupDropTarget` body case.
pub(crate) fn group_body_slot(group_idx: usize, y: f64, height: f64) -> usize {
    if y < height / 2.0 { group_idx } else { group_idx + 1 }
}

/// The insertion slot for a drop at `x` px from the left edge of tab
/// `tab_index`, `width` px wide: the left half inserts before the tab, and
/// from its midpoint on, after it (WORKSPACE.md "Moving a Panel to Another
/// Group"; row 131). The twin of Swift's `dockTabDropSlot`.
pub(crate) fn tab_drop_slot(tab_index: usize, x: f64, width: f64) -> usize {
    if x < width / 2.0 { tab_index } else { tab_index + 1 }
}

pub(crate) fn tab_caret(rect_of: impl Fn(usize) -> Option<FeedbackRect>, index: usize) -> Option<FeedbackRect> {
    if let Some((x, y, _, h)) = rect_of(index) {
        return Some((x, y, 3.0, h));
    }
    let prev = index.checked_sub(1)?;
    let (x, y, w, h) = rect_of(prev)?;
    Some((x + w - 3.0, y, 3.0, h))
}

/// The dock's drop feedback during a drag (row 124; design note
/// `2026-11-13-jas-DESIGN-row124-dock-drop-overlay.md` in the seat record).
///
/// The dock tree reads the drag signals with `peek()` and MUST keep doing so:
/// a subscribed dock re-render mid-drag destroys the drag's source element and
/// the drag dies (`build_dock_groups`). This overlay is a SIBLING inside the
/// pane area, so it is the one reader that subscribes; its re-render touches
/// only itself. It draws the group-slot bar, the tab-bar caret (row 127) and a
/// cover over the dragged group, reading the rectangles from the DOM at render
/// time.
#[component]
pub(crate) fn DockDropOverlay() -> Element {
    let ds = use_context::<DragState>();
    #[allow(unused_variables)] // read only on wasm, for the tab-bar caret's panels
    let app = use_context::<Rc<RefCell<AppState>>>();
    let source = (ds.drag_source)();
    let target = (ds.drop_target)();
    // Filled only on wasm (the DOM read); native builds render none.
    #[allow(unused_mut)]
    let mut bars: Vec<FeedbackRect> = Vec::new();
    #[allow(unused_mut)]
    let mut covers: Vec<FeedbackRect> = Vec::new();
    #[cfg(target_arch = "wasm32")]
    if source.is_some() {
        let doc = web_sys::window().and_then(|w| w.document());
        let origin = doc.as_ref()
            .and_then(|d| d.get_element_by_id("jas-pane-area"))
            .map(|a| { let r = a.get_bounding_client_rect(); (r.left(), r.top()) })
            .unwrap_or((0.0, 0.0));
        let rect = |dock: usize, g: usize| -> Option<FeedbackRect> {
            let el = doc.as_ref()?.get_element_by_id(&crate::workspace::test_hook::dock_group_dom_id(dock, g))?;
            let r = el.get_bounding_client_rect();
            Some((r.left() - origin.0, r.top() - origin.1, r.width(), r.height()))
        };
        if let Some(DropTarget::GroupSlot { dock_id, group_idx }) = target {
            if let Some(b) = slot_bar(|g| rect(dock_id.0, g), group_idx) {
                bars.push(b);
            }
        }
        if let Some(DropTarget::TabBar { group, index }) = target {
            // The tab at `index` in that group, by the dock's own tab id rule.
            let kinds: Vec<crate::workspace::workspace::PanelKind> = app.borrow().workspace_layout
                .dock(group.dock_id)
                .and_then(|d| d.groups.get(group.group_idx))
                .map(|g| g.panels.clone())
                .unwrap_or_default();
            let tab = |i: usize| -> Option<FeedbackRect> {
                let kind = *kinds.get(i)?;
                let id = crate::workspace::test_hook::tab_dom_id(panel_kind_to_content_id(kind));
                let r = doc.as_ref()?.get_element_by_id(&id)?.get_bounding_client_rect();
                Some((r.left() - origin.0, r.top() - origin.1, r.width(), r.height()))
            };
            // Every panel drop lands at `index` (a cross-group move passes it
            // as `to_index` since row 128), so the caret is drawn there.
            if let Some(c) = tab_caret(tab, index) {
                bars.push(c);
            }
        }
        if let Some(DragPayload::Group(addr)) = source {
            if let Some(c) = rect(addr.dock_id.0, addr.group_idx) {
                covers.push(c);
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    { let _ = (&source, &target); }
    rsx! {
        for (i, (x, y, w, h)) in bars.into_iter().enumerate() {
            div {
                key: "drop-bar-{i}",
                style: "position:absolute; left:{x}px; top:{y}px; width:{w}px; height:{h}px; background-color:{THEME_ACCENT}; border-radius:1px; pointer-events:none; z-index:890;",
            }
        }
        for (i, (x, y, w, h)) in covers.into_iter().enumerate() {
            div {
                key: "drag-cover-{i}",
                style: "position:absolute; left:{x}px; top:{y}px; width:{w}px; height:{h}px; background-color:rgba(0,0,0,0.45); pointer-events:none; z-index:889;",
            }
        }
    }
}

#[cfg(test)]
mod dock_drop_overlay_tests {
    use super::slot_bar;

    fn rects(g: usize) -> Option<(f64, f64, f64, f64)> {
        // three groups stacked at x=10, width 200: heights 100, 50, 80
        [(10.0, 0.0, 200.0, 100.0), (10.0, 100.0, 200.0, 50.0), (10.0, 150.0, 200.0, 80.0)].get(g).copied()
    }

    #[test]
    fn a_slot_at_a_group_is_a_bar_on_its_top_edge() {
        assert_eq!(slot_bar(rects, 0), Some((10.0, 0.0, 200.0, 3.0)));
        assert_eq!(slot_bar(rects, 2), Some((10.0, 150.0, 200.0, 3.0)));
    }

    #[test]
    fn the_slot_past_the_end_is_a_bar_on_the_last_groups_bottom_edge() {
        assert_eq!(slot_bar(rects, 3), Some((10.0, 227.0, 200.0, 3.0)));
    }

    fn tabs(i: usize) -> Option<(f64, f64, f64, f64)> {
        // two tabs in a row at y=20, height 25: widths 55 and 74
        [(100.0, 20.0, 55.0, 25.0), (155.0, 20.0, 74.0, 25.0)].get(i).copied()
    }

    #[test]
    fn a_tab_caret_is_on_the_tabs_left_edge_and_past_the_end_on_the_last_tabs_right() {
        use super::tab_caret;
        assert_eq!(tab_caret(tabs, 0), Some((100.0, 20.0, 3.0, 25.0)));
        assert_eq!(tab_caret(tabs, 1), Some((155.0, 20.0, 3.0, 25.0)));
        assert_eq!(tab_caret(tabs, 2), Some((226.0, 20.0, 3.0, 25.0)));
        assert_eq!(tab_caret(|_| None, 0), None);
        assert_eq!(tab_caret(tabs, 4), None);
    }

    /// Row 131: the half is the tab's own midpoint, not a fixed 30 px. Measured
    /// on the web before the fix (probe `half131.py`): a 73.5 px Swatches tab
    /// took a drop at +33 px, LEFT of its midpoint 36.75, as "after" it. The
    /// twin of Swift's `dockTabDropSlot` arms (`theMidpointBelongsToTheRightHalf`).
    #[test]
    fn a_tab_drop_slot_splits_the_tab_at_its_own_midpoint() {
        use super::tab_drop_slot;
        assert_eq!(tab_drop_slot(1, 33.0, 73.5), 1, "left of a wide tab's midpoint: before it");
        assert_eq!(tab_drop_slot(1, 36.75, 73.5), 2, "the midpoint belongs to the right half");
        assert_eq!(tab_drop_slot(1, 36.7, 73.5), 1);
        assert_eq!(tab_drop_slot(0, 2.0, 73.5), 0);
        assert_eq!(tab_drop_slot(0, 70.0, 73.5), 1);
        assert_eq!(tab_drop_slot(2, 25.0, 40.0), 3, "past a narrow tab's midpoint: after it");
        assert_eq!(tab_drop_slot(2, 15.0, 40.0), 2, "before a narrow tab's midpoint: before it");
    }

    /// Row 132: a tab dropped on a group's body makes a new group above the
    /// group in the upper half of the GROUP's own height, below it from the
    /// midpoint on. Measured on the web before the fix (probe `body132.py`,
    /// a 225 px group): drops at +138 and +166, in the LOWER half, went ABOVE,
    /// because the side came from the hovered child widget's local y (10 px into
    /// the hex row and the colour bar). After the fix both go below. (A drop at
    /// the exact middle sits on the boundary and separates nothing.) Twin of Swift's
    /// `dockGroupDropTarget` body arms, case for case.
    #[test]
    fn a_group_body_slot_splits_the_group_at_its_own_midpoint() {
        use super::group_body_slot;
        assert_eq!(group_body_slot(3, 28.0, 224.0), 3, "just under the tab bar: above");
        assert_eq!(group_body_slot(3, 111.9, 224.0), 3);
        assert_eq!(group_body_slot(3, 112.0, 224.0), 4, "the midpoint belongs to the lower half");
        assert_eq!(group_body_slot(3, 214.0, 224.0), 4, "near the bottom: below");
    }

    /// Row 133: a whole group dropped at a dock slot lands at the bar. Measured
    /// on the web before the fix (probe `group133.py`): group 0 onto group 2's
    /// lower half (slot 3) landed below group 3, one past the bar; the backward
    /// control was right. Twins of Swift's row 133 arms, case for case.
    #[test]
    fn a_group_dropped_at_a_slot_lands_at_the_bar() {
        use super::group_slot_drop_index;
        use crate::workspace::workspace::{DockId, GroupAddr, WorkspaceLayout};
        let order = |l: &WorkspaceLayout| l.anchored[0].1.groups.iter().map(|g| g.panels.clone()).collect::<Vec<_>>();
        let moved = |from: usize, slot: usize| {
            let mut l = WorkspaceLayout::default_layout();
            let did = l.anchored[0].1.id;
            let f = GroupAddr { dock_id: did, group_idx: from };
            l.move_group_within_dock(did, from, group_slot_drop_index(f, did, slot));
            order(&l)
        };
        let g = order(&WorkspaceLayout::default_layout());
        assert_eq!(moved(0, 3)[..4], [g[1].clone(), g[2].clone(), g[0].clone(), g[3].clone()], "forward, lower half of group 2");
        assert_eq!(moved(3, 0)[..4], [g[3].clone(), g[0].clone(), g[1].clone(), g[2].clone()], "backward, upper half of group 0");
        assert_eq!(moved(0, 2)[..4], [g[1].clone(), g[0].clone(), g[2].clone(), g[3].clone()], "forward, upper half of group 2");
        assert_eq!(moved(3, 1)[..4], [g[0].clone(), g[3].clone(), g[1].clone(), g[2].clone()], "backward, lower half of group 0");
        assert_eq!(moved(1, 1), g, "its own upper half");
        assert_eq!(moved(1, 2), g, "its own lower half");
        // Into another dock the slot is the index unchanged.
        let other = DockId(99);
        assert_eq!(group_slot_drop_index(GroupAddr { dock_id: DockId(1), group_idx: 0 }, other, 3), 3);
    }

    #[test]
    fn a_dock_with_no_groups_and_a_slot_far_past_the_end_draw_nothing() {
        assert_eq!(slot_bar(|_| None, 0), None);
        assert_eq!(slot_bar(rects, 5), None);
    }
}

// ---------------------------------------------------------------------------
// FloatingDocksView — all floating dock overlays
// ---------------------------------------------------------------------------

/// Renders every floating dock as a position:absolute overlay in the pane
/// area, whose frame its `x`, `y` are in (WORKSPACE.md "Floating dock
/// positions", row 118). Until 11-13 it was position:fixed, in the WINDOW's
/// frame, while `clamp_floating_docks` was handed the area's size, so a drop
/// with the pointer over the menubar left the dock covering the menu titles.
#[component]
pub(crate) fn FloatingDocksView() -> Element {
    let act = use_context::<Act>();
    let app = use_context::<Rc<RefCell<AppState>>>();
    let ds = use_context::<DragState>();
    let pms = use_context::<PanelMenuState>();
    let mbs = use_context::<MenuBarState>();
    // Subscribe to revision so we re-render when state changes.
    let revision = use_context::<Signal<u64>>();
    let _ = revision();
    // A title drag moves the dock through `layout_act`, which bumps only this.
    let _ = (ds.layout_revision)();
    let mut title_drag = ds.title_drag;

    let (floating_snapshot, live_panel_overrides, panel_state_table,
         live_state_map, selection_preds, z_order, active_doc_view, active_appearance) = {
        let st = app.borrow();
        let floating = st.workspace_layout.floating.clone();
        let panel_ov = build_live_panel_overrides(&st);
        let panel_table = live_panel_state_table(&st);
        let state_map = build_live_state_map(&st);
        let preds = build_selection_predicates(&st);
        let z = st.workspace_layout.z_order.clone();
        let active_doc = crate::interpreter::renderer::build_active_document_view(&st);
        let app_name = st.workspace_layout.appearance.clone();
        (floating, panel_ov, panel_table, state_map, preds, z, active_doc, app_name)
    };

    let floating_nodes: Vec<Result<VNode, RenderError>> = floating_snapshot.iter().map(|fd| {
        let fid = fd.dock.id;
        let fx = fd.x;
        let fy = fd.y;
        let fw = fd.dock.width;
        let act_front = act.0.clone();
        let act_redock = act.0.clone();
        let fgroups = build_dock_groups(
            fid,
            &fd.dock.groups,
            &act.0,
            ds.drag_source,
            ds.drop_target,
            ds.was_dropped,
            ds.last_drag_pos,
            pms.open,
            mbs.open_menu,
            &live_panel_overrides,
            &panel_state_table,
            &live_state_map,
            &selection_preds,
            &active_doc_view,
            &active_appearance,
        );
        let z = 900 + z_order.iter().position(|&id| id == fid).unwrap_or(0);

        rsx! {
            div {
                key: "floating-{fid:?}",
                style: "position:absolute; left:{fx}px; top:{fy}px; width:{fw}px; background-color:{THEME_BG}; border-width:1px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{THEME_BORDER}; border-left-color:{THEME_BORDER}; box-shadow:4px 4px 12px rgba(0,0,0,0.4); border-radius:4px; z-index:{z}; display:flex; flex-direction:column; overflow:hidden;",
                onmousedown: move |evt: Event<MouseData>| {
                    evt.stop_propagation();
                    (act_front.borrow_mut())(Box::new(move |st: &mut AppState| {
                        st.workspace_layout.bring_to_front(fid);
                    }));
                },

                // Title bar: drag to reposition, double-click to redock
                div {
                    style: "height:20px; background-color:{THEME_BG_DARK}; cursor:grab; display:flex; align-items:center; padding:0 6px; font-size:10px; color:{THEME_TEXT_DIM}; user-select:none;",
                    onmousedown: move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        // No native drag from this press (row 118, measured 11-13): the
                        // dock now redraws under the pointer during a title drag, and
                        // Chrome resolves a drag's source at the PRESS point, where a
                        // fast first move can have put this dock's tab. That started a
                        // tab drag, and its dragend detached the panel into a new dock.
                        evt.prevent_default();
                        let coords = evt.data().page_coordinates();
                        title_drag.set(Some((fid, coords.x - fx, coords.y - fy)));
                    },
                    ondoubleclick: move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        title_drag.set(None);
                        (act_redock.borrow_mut())(Box::new(move |st: &mut AppState| {
                            crate::workspace::layout_apply::layout_apply(
                                &mut st.workspace_layout,
                                &crate::workspace::layout_apply::op_redock(fid),
                            );
                        }));
                    },
                }

                for g in fgroups {
                    {g}
                }
            }
        }
    }).collect();

    // (borrow already dropped above)

    rsx! {
        for fdock in floating_nodes {
            {fdock}
        }
    }
}

#[cfg(test)]
mod stroke_panel_override_tests {
    use super::*;
    use crate::workspace::app_state::{AppState, TabState};
    use crate::document::document::ElementSelection;
    // `Element` in this module resolves to Dioxus's VNode result, so
    // reach the geometry enum by an explicit alias.
    use crate::geometry::element::{
        CommonProps, Color, Stroke, RectElem, Element as GeoEl,
    };

    // decision-5a: the Stroke panel Weight must reflect the SELECTED
    // element's stroke width (its baked / effective width after the
    // scale counter-scale work), not the app default — and fall back to
    // the app default stroke when nothing is selected. Rust already
    // does this in build_live_panel_overrides; these lock the parity
    // with the Python / Swift / OCaml ports.

    fn select_rect_with_stroke(st: &mut AppState, stroke: Option<Stroke>) {
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let r = GeoEl::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 50.0, rx: 0.0, ry: 0.0,
            fill: None,
            stroke,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let mut new_doc = st.tabs[st.active_tab].model.document().clone();
        if let Some(GeoEl::Layer(layer)) = new_doc.layers.get_mut(0) {
            layer.children = vec![std::rc::Rc::new(r)];
        }
        new_doc.selection = vec![ElementSelection::all(vec![0, 0])];
        st.tabs[st.active_tab].model.set_document_for_test(new_doc);
    }

    fn select_element(st: &mut AppState, e: GeoEl) {
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let mut new_doc = st.tabs[st.active_tab].model.document().clone();
        if let Some(GeoEl::Layer(layer)) = new_doc.layers.get_mut(0) {
            layer.children = vec![std::rc::Rc::new(e)];
        }
        new_doc.selection = vec![ElementSelection::all(vec![0, 0])];
        st.tabs[st.active_tab].model.set_document_for_test(new_doc);
    }

    // Brushes panel data fix: the live-state map must carry a non-empty
    // _brush_libraries so the panel data namespace resolves
    // data.brush_libraries[lib.id].name / .brushes.
    #[test]
    fn live_state_map_carries_brush_libraries() {
        let st = AppState::new();
        let m = build_live_state_map(&st);
        let bl = m.get("_brush_libraries").expect("_brush_libraries present");
        let obj = bl.as_object().expect("_brush_libraries is an object");
        assert!(obj.contains_key("default_brushes"),
            "default_brushes seeded, got keys {:?}", obj.keys().collect::<Vec<_>>());
        let name = bl.pointer("/default_brushes/name").and_then(|v| v.as_str());
        assert_eq!(name, Some("Default Brushes"));
    }

    // End-to-end render-context check for the Brushes panel body: build the
    // context the dock renders with (`panel_body_eval_ctx_for`) and evaluate
    // the real disclosure-label / tile-foreach expressions from brushes.yaml.
    #[test]
    fn panel_body_eval_ctx_uses_active_appearance_colors() {
        let raw = include_str!(concat!("../../../test_fixtures/", "appearance_theme/appearance_colors.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid appearance_colors.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 4);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let app = c["appearance"].as_str().unwrap();
            let mut st = AppState::new();
            st.workspace_layout.appearance = app.to_string();
            let ctx = panel_body_eval_ctx_for(&st, "stroke_panel_content").expect("stroke panel ctx");
            let colors = &ctx["theme"]["colors"];
            for (k, want) in c["expected_colors"].as_object().unwrap() {
                assert_eq!(colors.get(k), Some(want), "{name}: theme.colors.{k} mismatch");
            }
        }
    }

    #[test]
    fn brushes_panel_body_expressions_resolve() {
        use crate::interpreter::expr;
        let st = AppState::new();
        let content_id = "brushes_panel_content";
        // The collision the body builder must scope away: the live SWATCHES
        // open_libraries (web_colors) is in the flat override map, and it must
        // NOT clobber the Brushes panel's own open_libraries default below.
        let overrides = build_live_panel_overrides(&st);
        assert_eq!(
            overrides.get("open_libraries")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|o| o.get("id"))
                .and_then(|v| v.as_str()),
            Some("web_colors"),
            "swatches override open_libraries present (the collision source)");
        // The builder the dock renders with (this test used to keep a copy).
        let ctx = panel_body_eval_ctx_for(&st, content_id).expect("the body context");

        // Outer foreach source.
        use crate::interpreter::expr_types::Value;
        let open = expr::eval("panel.open_libraries", &ctx);
        let open_json = match open { Value::List(ref v) => serde_json::Value::Array(v.clone()), Value::Str(ref s) => serde_json::from_str(s).unwrap_or(serde_json::Value::Null), _ => serde_json::Value::Null };
        let arr = open_json.as_array().expect("open_libraries is a list");
        assert_eq!(arr.len(), 1, "one open library, got {:?}", open_json);
        let lib_id = arr[0].get("id").and_then(|v| v.as_str()).unwrap_or("");
        assert_eq!(lib_id, "default_brushes", "lib.id");

        // Build the foreach child scope and evaluate the disclosure label.
        let mut child = ctx.as_object().unwrap().clone();
        child.insert("lib".into(), arr[0].clone());
        let child_ctx = serde_json::Value::Object(child);
        let name = expr::eval("data.brush_libraries[lib.id].name", &child_ctx);
        assert_eq!(name.to_string_coerce(), "Default Brushes",
            "disclosure label resolved (got {:?})", name);

        // The disclosure renders its label via eval_text (the {{...}} form),
        // and the tile foreach source is also an indexed data path. Pin both
        // through the exact render entrypoints.
        let label_text = expr::eval_text("{{data.brush_libraries[lib.id].name}}", &child_ctx);
        assert_eq!(label_text, "Default Brushes", "eval_text label (got {:?})", label_text);
        let brushes = expr::eval("data.brush_libraries[lib.id].brushes", &child_ctx);
        let brushes_json = match brushes { Value::List(ref v) => serde_json::Value::Array(v.clone()), Value::Str(ref s) => serde_json::from_str(s).unwrap_or(serde_json::Value::Null), _ => serde_json::Value::Null };
        assert!(brushes_json.as_array().map(|a| !a.is_empty()).unwrap_or(false),
            "tile foreach source non-empty (got {:?})", brushes_json);
    }

    /// **The engine's Stroke overlay is this dock's, key for key and value for
    /// value** (`stroke_host::live_values`, read by `panel_scope`'s engine
    /// scope). The stroke differs from the panel's defaults in EVERY field the
    /// selection supplies, so the keys whose web value changes when the element
    /// is selected are exactly the selection-derived ones, and the engine's
    /// keys must be that set. A field dropped from either side reds here.
    #[test]
    fn the_engines_stroke_overlay_is_the_docks() {
        use crate::geometry::element::{ArrowAlign, Arrowhead, Color, LineCap, LineJoin, Stroke, StrokeAlign};
        let unselected = build_live_panel_overrides(&AppState::new());
        let mut stroke = Stroke::new(Color::BLACK, 3.5);
        stroke.linecap = LineCap::Square;
        stroke.linejoin = LineJoin::Bevel;
        stroke.start_arrow = Arrowhead::SimpleArrow;
        stroke.end_arrow = Arrowhead::OpenArrow;
        stroke.start_arrow_scale = 150.0;
        stroke.end_arrow_scale = 175.0;
        stroke.arrow_align = ArrowAlign::CenterAtEnd;
        stroke.miter_limit = 4.0;
        stroke.align = StrokeAlign::Inside;
        stroke.dash_pattern = [3.0, 1.0, 5.0, 2.0, 7.0, 4.0];
        stroke.dash_len = 6;
        stroke.dash_align_anchors = true;
        let mut st = AppState::new();
        select_element(&mut st, GeoEl::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: Some(stroke), common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        }));
        let web = build_live_panel_overrides(&st);
        let model = &st.tab().unwrap().model;
        let engine = crate::interpreter::stroke_host::live_values(model.document(), &st.stroke_panel, model.default_stroke);
        // The candidates are the Stroke panel's declared fields (the spec's
        // `state:` keys), never a list taken from either implementation.
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let declared = ws.panel_state_defaults(crate::interpreter::stroke_host::STROKE_PANEL);
        assert!(declared.len() > 10, "the Stroke panel declares {} fields", declared.len());
        let mut from_selection: Vec<&String> = web.keys()
            .filter(|k| declared.contains_key(k.as_str()) && unselected.get(*k) != web.get(*k))
            .collect();
        from_selection.sort();
        let mut engine_keys: Vec<&String> = engine.keys().collect();
        engine_keys.sort();
        assert_eq!(engine_keys, from_selection, "the engine overlays a different set of Stroke fields");
        for k in engine.keys() {
            assert_eq!(engine.get(k), web.get(k), "Stroke field {k}: the engine and the dock disagree");
        }
    }

    /// Several selected elements: a field is blank where they differ, in the
    /// Character and the Object Properties panels (ruled 2026-12-29).
    #[test]
    fn several_elements_follow_the_shared_cases() {
        use crate::interpreter::renderer::commit_panel_field;
        use crate::workspace::workspace::PanelKind;
        let raw = include_str!(concat!("../../../test_fixtures/", "properties/several_elements.json"));
        let data: serde_json::Value = serde_json::from_str(raw).unwrap();
        let cases = data["cases"].as_array().unwrap();
        assert!(cases.len() >= 12);
        let mut wrong = vec![];
        for c in cases {
            let drawn: String = c["elements"].as_array().unwrap().iter().map(|e| e.as_str().unwrap()).collect();
            let mut doc = crate::geometry::svg::svg_to_document(
                &format!("<svg xmlns='http://www.w3.org/2000/svg'><g>{drawn}</g></svg>"));
            doc.selection = c["select"].as_array().unwrap().iter()
                .map(|i| ElementSelection::all(vec![0, i.as_u64().unwrap() as usize])).collect();
            let mut st = AppState::new();
            st.tabs = vec![TabState::new()];
            st.active_tab = 0;
            st.tabs[0].model.set_document_for_test(doc);
            let kind = match c["panel"].as_str().unwrap() {
                "character" => PanelKind::Character,
                "properties" => PanelKind::Properties,
                "opacity" => PanelKind::Opacity,
                other => panic!("no panel {other}"),
            };
            let mut ask = |st: &AppState, want: &str| for (k, want) in c[want].as_object().unwrap() {
                let got = build_live_panel_overrides(st)[k].clone();
                if got.as_f64().zip(want.as_f64()).map_or(&got != want, |(a, b)| (a - b).abs() > 0.01) {
                    wrong.push(format!("{}: {k} shows {got}, want {want}", c["name"]));
                }
            };
            ask(&st, "shows");
            if let Some(commit) = c["commit"].as_array() {
                commit_panel_field(&mut st, Some(kind), commit[0].as_str().unwrap(), &commit[1]);
                ask(&st, "then");
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    // Part B.3: rotation / opacity / blend from the selected element.
    #[test]
    fn properties_attrs_from_first_selected() {
        use crate::geometry::element::{Transform, BlendMode};
        let mut st = AppState::new();
        let e = GeoEl::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None,
            common: CommonProps {
                transform: Some(Transform::rotate(90.0)),
                opacity: 0.5,
                mode: BlendMode::Multiply,
                ..Default::default()
            },
            fill_gradient: None, stroke_gradient: None,
        });
        select_element(&mut st, e);
        let m = build_live_panel_overrides(&st);
        // Transform::rotate(90.0) is CW in SVG y-down space, so CCW display is -90.0.
        assert!((m.get("prop_rotation").and_then(|v| v.as_f64()).unwrap() + 90.0).abs() < 0.01);
        assert_eq!(m.get("prop_opacity").and_then(|v| v.as_f64()), Some(50.0));
        assert_eq!(m.get("prop_blend").and_then(|v| v.as_str()), Some("multiply"));
    }

    // SHEAR-FIELD T1: the panel shows the first selected element's decomposed
    // shear. A transform (a=1,b=0,c=1,d=1,e=0,f=0) decomposes to shear ~= 45.
    #[test]
    fn properties_shear_from_first_selected() {
        use crate::geometry::element::Transform;
        let mut st = AppState::new();
        let e = GeoEl::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None,
            common: CommonProps {
                transform: Some(Transform { a: 1.0, b: 0.0, c: 1.0, d: 1.0, e: 0.0, f: 0.0 }),
                ..Default::default()
            },
            fill_gradient: None, stroke_gradient: None,
        });
        select_element(&mut st, e);
        let m = build_live_panel_overrides(&st);
        assert!((m.get("prop_shear").and_then(|v| v.as_f64()).unwrap() + 45.0).abs() < 0.01,
            "prop_shear={:?}", m.get("prop_shear"));
        // Shear Options horizontal +30deg (c = -tan(30deg)) must read back +30.0.
        let e2 = GeoEl::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None,
            common: CommonProps {
                transform: Some(crate::algorithms::transform_apply::shear_matrix(30.0, "horizontal", 0.0, 5.0, 5.0)),
                ..Default::default()
            },
            fill_gradient: None, stroke_gradient: None,
        });
        select_element(&mut st, e2);
        let m2 = build_live_panel_overrides(&st);
        assert!((m2.get("prop_shear").and_then(|v| v.as_f64()).unwrap() - 30.0).abs() < 0.01,
            "prop_shear={:?}", m2.get("prop_shear"));
    }

    #[test]
    fn properties_attrs_default_no_selection() {
        // A tab with an empty selection (the realistic "nothing selected"
        // case; the panel only renders with a document open).
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let m = build_live_panel_overrides(&st);
        assert_eq!(m.get("prop_rotation").and_then(|v| v.as_f64()), Some(0.0));
        assert_eq!(m.get("prop_shear").and_then(|v| v.as_f64()), Some(0.0));
        assert_eq!(m.get("prop_opacity").and_then(|v| v.as_f64()), Some(100.0));
        assert_eq!(m.get("prop_blend").and_then(|v| v.as_str()), Some("normal"));
    }

    #[test]
    fn weight_from_selected_element() {
        let mut st = AppState::new();
        // A scaled element baked its stroke to 2.5pt — the panel shows it.
        select_rect_with_stroke(&mut st, Some(Stroke::new(Color::BLACK, 2.5)));
        let m = build_live_panel_overrides(&st);
        assert_eq!(m.get("weight").and_then(|v| v.as_f64()), Some(2.5));
    }

    #[test]
    fn cap_join_from_selected_element() {
        use crate::geometry::element::{LineCap, LineJoin};
        let mut st = AppState::new();
        let mut s = Stroke::new(Color::BLACK, 1.0);
        s.linecap = LineCap::Round;
        s.linejoin = LineJoin::Bevel;
        select_rect_with_stroke(&mut st, Some(s));
        let m = build_live_panel_overrides(&st);
        assert_eq!(m.get("cap").and_then(|v| v.as_str()), Some("round"));
        assert_eq!(m.get("join").and_then(|v| v.as_str()), Some("bevel"));
    }

    /// With nothing selected the Weight field shows the width that the next
    /// element of THIS document takes, whichever tab a weight was typed in and
    /// whatever wrote the default since (row 783).
    #[test]
    fn the_weight_shown_is_the_next_elements() {
        fn both(st: &AppState) -> (Option<f64>, Option<f64>) {
            (build_live_panel_overrides(st).get("weight").and_then(|v| v.as_f64()),
             st.tab().and_then(|t| t.model.default_stroke).map(|s| s.width))
        }
        let mut st = AppState::new();
        st.tabs.clear();
        st.add_tab(TabState::new());
        st.commit_stroke_field("weight", &serde_json::json!(5.0));
        assert_eq!(both(&st), (Some(5.0), Some(5.0)), "a typed weight");
        st.add_tab(TabState::new());
        let (shown, next) = both(&st);
        assert_eq!(shown, next, "a new document");
        st.commit_stroke_field("weight", &serde_json::json!(3.0));
        assert_eq!(both(&st), (Some(3.0), Some(3.0)), "a weight typed there");
        st.show_tab(0);
        assert_eq!(both(&st), (Some(3.0), Some(3.0)), "the first document again: the weight in hand");
        st.reset_fill_stroke_defaults();
        assert_eq!(both(&st), (Some(1.0), Some(1.0)), "after a reset");
        // Without a default stroke the field keeps the weight last given to
        // the panel, not another document's (STROKE.md).
        st.commit_stroke_field("weight", &serde_json::json!(4.0));
        st.fill_on_top = false;
        crate::interpreter::renderer::dispatch_action("set_active_color_none", &serde_json::Map::new(), &mut st);
        assert_eq!(both(&st), (Some(4.0), None), "no stroke");
        st.app_default_stroke = Some(Stroke::new(Color::BLACK, 9.0));
        assert_eq!(both(&st).0, Some(4.0), "no stroke here, one elsewhere");
        // With no document open the app's default is the next one's.
        st.tabs.clear();
        st.active_tab = 0;
        assert_eq!(both(&st), (Some(9.0), None), "no document");
    }

    #[test]
    fn no_selection_uses_app_default() {
        let mut st = AppState::new();  // app_default_stroke width 1.0
        // Selection empty -> fall back to the app default stroke width.
        let m = build_live_panel_overrides(&st);
        assert_eq!(m.get("weight").and_then(|v| v.as_f64()), Some(1.0));
    }

    // ARROWSCALE (JYH 2026-07-25): the arrowhead shape, scale and align the
    // panel DISPLAYS are the selected element's, exactly like weight/cap/join.
    // This is JYH's repro at the true layer: the head renders the element's
    // scale, so the Scale field MUST show that same scale or the head is a
    // size the panel never displayed and committing the shown value jumps it.
    #[test]
    fn arrowheads_from_selected_element() {
        use crate::geometry::element::{Arrowhead, ArrowAlign};
        let mut st = AppState::new();
        let mut s = Stroke::new(Color::BLACK, 5.0);
        s.start_arrow = Arrowhead::SimpleArrow;
        s.end_arrow = Arrowhead::Circle;
        s.start_arrow_scale = 50.0;
        s.end_arrow_scale = 175.0;
        s.arrow_align = ArrowAlign::CenterAtEnd;
        select_rect_with_stroke(&mut st, Some(s));
        let m = build_live_panel_overrides(&st);
        assert_eq!(m.get("start_arrowhead").and_then(|v| v.as_str()), Some("simple_arrow"));
        assert_eq!(m.get("end_arrowhead").and_then(|v| v.as_str()), Some("circle"));
        // The heart of the repro: DISPLAYED scale IS the element's scale.
        assert_eq!(m.get("start_arrowhead_scale").and_then(|v| v.as_f64()), Some(50.0));
        assert_eq!(m.get("end_arrowhead_scale").and_then(|v| v.as_f64()), Some(175.0));
        assert_eq!(m.get("arrow_align").and_then(|v| v.as_str()), Some("center_at_end"));
    }

    // With nothing selected the panel shows the stroke the next line takes:
    // the document's own default, and the app's with no document open.
    #[test]
    fn with_nothing_selected_the_open_documents_default_is_shown() {
        let default = |width: f64| Some(crate::geometry::element::Stroke {
            start_arrow_scale: width, ..crate::geometry::element::Stroke::new(crate::geometry::element::Color::BLACK, width)
        });
        let mut st = AppState::new();
        st.tabs.clear();
        st.app_default_stroke = default(3.0);
        let shown = |st: &AppState| {
            let m = build_live_panel_overrides(st);
            (m["weight"].as_f64(), m["start_arrowhead_scale"].as_f64())
        };
        assert_eq!(shown(&st), (Some(3.0), Some(3.0)), "no document is open");
        st.tabs.push(TabState::new());
        st.active_tab = 0;
        st.tabs[0].model.default_stroke = default(4.0);
        assert_eq!(shown(&st), (Some(4.0), Some(4.0)), "the document's own");
    }

    #[test]
    fn selected_without_stroke_uses_app_default() {
        let mut st = AppState::new();
        select_rect_with_stroke(&mut st, None);  // rect has no stroke
        let m = build_live_panel_overrides(&st);
        assert_eq!(m.get("weight").and_then(|v| v.as_f64()), Some(1.0));
    }
}

#[cfg(test)]
mod concept_tests {
    use super::*;

    #[test]
    fn workspace_concepts_list_exposes_sorted_registry() {
        // data.concepts for the Concepts panel: the registered packs as a
        // sorted [{id,name,description}] list (CONCEPTS.md §6 / 3a).
        let v = crate::interpreter::workspace::concepts_list();
        let arr = v.as_array().expect("a list");
        let ids: Vec<&str> = arr.iter()
            .filter_map(|c| c.get("id").and_then(|i| i.as_str()))
            .collect();
        assert_eq!(ids, vec!["gear", "regular_polygon", "spiral", "star"]);
        // Names are present (so {{concept.name}} renders).
        assert!(arr.iter().all(|c| c.get("name").and_then(|n| n.as_str()).is_some()));
    }
}

// ── Paragraph panel text-kind gating + attr read-back seam tests ──
//
// Cross-language-equivalent port of the text-kind gating and indent
// read-back cases from the Python reference suite
// jas/panels/paragraph_panel_state_test.py
// (TestSyncParagraphPanelFromSelection + TestPhase3bParagraphAttrReads).
// In Rust these live-panel values are computed in
// `build_live_panel_overrides`: `text_selected` / `area_text_selected`
// mark whether a text element (and specifically an area-text element)
// is selected, and the paragraph-wrapper attrs are aggregated onto the
// panel keys. (The panel->element WRITE path — apply / mutual
// exclusion / reset / alignment sync — is already covered by the
// existing paragraph tests in interpreter/renderer.rs.)
#[cfg(test)]
mod paragraph_gating_tests {
    use super::*;
    use crate::workspace::app_state::{AppState, TabState};
    use crate::document::document::ElementSelection;
    use crate::geometry::element::{
        CommonProps, Color, Fill, RectElem, TextElem, TextPathElem, Element as GeoEl,
    };
    use crate::geometry::tspan::Tspan;

    fn ensure_tab(st: &mut AppState) {
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
    }

    /// Put `children` under layer 0 and select every listed path.
    fn state_with(children: Vec<GeoEl>, selection: Vec<Vec<usize>>) -> AppState {
        let mut st = AppState::new();
        ensure_tab(&mut st);
        let mut new_doc = st.tabs[st.active_tab].model.document().clone();
        if let Some(GeoEl::Layer(layer)) = new_doc.layers.get_mut(0) {
            layer.children = children.into_iter().map(std::rc::Rc::new).collect();
        }
        new_doc.selection = selection.into_iter().map(ElementSelection::all).collect();
        st.tabs[st.active_tab].model.set_document_for_test(new_doc);
        st
    }

    fn text(width: f64, height: f64) -> GeoEl {
        GeoEl::Text(TextElem::from_string(
            0.0, 0.0, "hi", "sans-serif", 12.0,
            "normal", "normal", "none", width, height,
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        ))
    }

    fn area_text_with_wrapper(w: Tspan) -> GeoEl {
        let mut t = TextElem::from_string(
            0.0, 0.0, "hello", "sans-serif", 12.0,
            "normal", "normal", "none", 200.0, 100.0,
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        );
        let body = Tspan { id: 1, content: "hello".into(), ..Tspan::default_tspan() };
        t.tspans = vec![w, body];
        GeoEl::Text(t)
    }

    fn get_bool(st: &AppState, key: &str) -> bool {
        build_live_panel_overrides(st).get(key).and_then(|v| v.as_bool())
            .unwrap_or_else(|| panic!("{key} missing / not a bool"))
    }

    fn get_f64(st: &AppState, key: &str) -> f64 {
        build_live_panel_overrides(st).get(key).and_then(|v| v.as_f64())
            .unwrap_or_else(|| panic!("{key} missing / not a number"))
    }

    fn get_str(st: &AppState, key: &str) -> String {
        build_live_panel_overrides(st).get(key).and_then(|v| v.as_str())
            .unwrap_or_else(|| panic!("{key} missing / not a string")).to_string()
    }

    #[test]
    fn point_text_enables_universal_only() {
        // width=0,height=0 -> point text.
        let st = state_with(vec![text(0.0, 0.0)], vec![vec![0, 0]]);
        assert!(get_bool(&st, "text_selected"));
        assert!(!get_bool(&st, "area_text_selected"));
    }

    #[test]
    fn area_text_enables_all() {
        let st = state_with(vec![text(200.0, 100.0)], vec![vec![0, 0]]);
        assert!(get_bool(&st, "text_selected"));
        assert!(get_bool(&st, "area_text_selected"));
    }

    #[test]
    fn text_path_enables_universal_only() {
        let tp = GeoEl::TextPath(TextPathElem::from_string(
            vec![], "path", 0.0, "sans-serif", 14.0,
            "normal", "normal", "none",
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        ));
        let st = state_with(vec![tp], vec![vec![0, 0]]);
        assert!(get_bool(&st, "text_selected"));
        assert!(!get_bool(&st, "area_text_selected"));
    }

    #[test]
    fn empty_selection_disables_panel() {
        let st = state_with(vec![text(200.0, 100.0)], vec![]);
        assert!(!get_bool(&st, "text_selected"));
        assert!(!get_bool(&st, "area_text_selected"));
    }

    #[test]
    fn non_text_selection_disables_panel() {
        let r = GeoEl::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let st = state_with(vec![r], vec![vec![0, 0]]);
        assert!(!get_bool(&st, "text_selected"));
        assert!(!get_bool(&st, "area_text_selected"));
    }

    #[test]
    fn mixed_area_and_point_disables_area_only_controls() {
        // "a control is enabled iff every selected text element supports
        // it" -> area_text_selected stays false when a point text is
        // also selected.
        let st = state_with(vec![text(200.0, 100.0), text(0.0, 0.0)],
                            vec![vec![0, 0], vec![0, 1]]);
        assert!(get_bool(&st, "text_selected"));
        assert!(!get_bool(&st, "area_text_selected"));
    }

    #[test]
    fn reads_para_wrapper_indents_and_bullets() {
        let w = Tspan {
            id: 0, content: String::new(),
            jas_role: Some("paragraph".into()),
            jas_left_indent: Some(18.0),
            jas_right_indent: Some(9.0),
            jas_hyphenate: Some(true),
            jas_list_style: Some("bullet-disc".into()),
            ..Tspan::default_tspan()
        };
        let st = state_with(vec![area_text_with_wrapper(w)], vec![vec![0, 0]]);
        assert_eq!(get_f64(&st, "left_indent"), 18.0);
        assert_eq!(get_f64(&st, "right_indent"), 9.0);
        assert!(get_bool(&st, "hyphenate"));
        assert_eq!(get_str(&st, "bullets"), "bullet-disc");
        assert_eq!(get_str(&st, "numbered_list"), "");
    }

    #[test]
    fn num_list_style_routes_to_numbered_dropdown() {
        let w = Tspan {
            id: 0, content: String::new(),
            jas_role: Some("paragraph".into()),
            jas_list_style: Some("num-decimal".into()),
            ..Tspan::default_tspan()
        };
        let st = state_with(vec![area_text_with_wrapper(w)], vec![vec![0, 0]]);
        assert_eq!(get_str(&st, "numbered_list"), "num-decimal");
        assert_eq!(get_str(&st, "bullets"), "");
    }

    #[test]
    fn a_number_on_which_the_paragraphs_differ_is_blank() {
        // PARAGRAPH.md §Selection model rule 2: two wrappers that differ on
        // left_indent have no one value, so the field is blank (null), not
        // the panel struct's own number. A field they agree on shows it.
        let w1 = Tspan {
            id: 0, content: String::new(), jas_role: Some("paragraph".into()),
            jas_left_indent: Some(12.0), jas_space_after: Some(6.0), ..Tspan::default_tspan()
        };
        let c1 = Tspan { id: 1, content: "first ".into(), ..Tspan::default_tspan() };
        let w2 = Tspan {
            id: 2, content: String::new(), jas_role: Some("paragraph".into()),
            jas_left_indent: Some(24.0), jas_space_after: Some(6.0), ..Tspan::default_tspan()
        };
        let c2 = Tspan { id: 3, content: "second".into(), ..Tspan::default_tspan() };
        let mut t = TextElem::from_string(
            0.0, 0.0, "first second", "sans-serif", 12.0,
            "normal", "normal", "none", 200.0, 100.0,
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        );
        t.tspans = vec![w1, c1, w2, c2];
        let mut st = state_with(vec![GeoEl::Text(t)], vec![vec![0, 0]]);
        st.paragraph_panel.left_indent = 7.0;
        assert_eq!(build_live_panel_overrides(&st)["left_indent"], serde_json::Value::Null);
        assert_eq!(get_f64(&st, "space_after"), 6.0);
    }
}

#[cfg(test)]
mod gradient_scope_tests {
    use super::*;
    use crate::document::document::ElementSelection;
    use crate::geometry::element::{CommonProps, Color, Element as GeoEl, Fill, RectElem};
    use crate::interpreter::gradient_host::{self, GRADIENT_PANEL};
    use crate::workspace::app_state::{AppState, TabState};
    use serde_json::json;

    /// A blue rect under layer 0, selected when `selected`, with its fill
    /// promoted to a radial gradient.
    fn radial_state(selected: bool) -> AppState {
        let mut st = AppState::new();
        st.tabs.push(TabState::new());
        st.active_tab = 0;
        let mut doc = st.tabs[0].model.document().clone();
        if let Some(GeoEl::Layer(layer)) = doc.layers.get_mut(0) {
            layer.children = vec![std::rc::Rc::new(GeoEl::Rect(RectElem {
                x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::rgb(0.0, 0.0, 1.0))), stroke: None,
                common: CommonProps::default(),
                fill_gradient: None, stroke_gradient: None,
            }))];
        }
        doc.selection = vec![ElementSelection::all(vec![0, 0])];
        st.tabs[0].model.set_document_for_test(doc);
        assert!(gradient_host::apply_render_key(&mut st.tabs[0].model, true, "gradient_type",
                                                &json!("radial")));
        if !selected {
            let mut doc = st.tabs[0].model.document().clone();
            doc.selection.clear();
            st.tabs[0].model.set_document_for_test(doc);
        }
        st
    }

    /// The web Gradient panel's body reads the SELECTION, as the engine's does
    /// (`panel_scope::engine_scope`), and it does so OVER the per-panel table:
    /// `grad_dither_checkbox` writes `set_panel_state dither`, and a boolean
    /// writes the negation of what it reads (W2b-7), so a stale table `dither`
    /// would negate the wrong value. Until this the body drew the declared
    /// black→white linear over a selected blue radial.
    #[test]
    fn the_gradient_body_reads_the_selection_over_the_table() {
        let mut st = radial_state(true);
        st.panel_state.insert(GRADIENT_PANEL.to_string(),
            serde_json::Map::from_iter([("dither".to_string(), json!(true)),
                                        ("type".to_string(), json!("linear"))]));
        let ctx = panel_body_eval_ctx_for(&st, GRADIENT_PANEL).expect("the body context");
        let p = &ctx["panel"];
        assert_eq!((&p["type"], &p["dither"]), (&json!("radial"), &json!(false)), "{p}");
        assert_eq!(p["stops"][0]["color"], json!("#0000ff"), "{p}");
    }

    /// GRADIENT.md §Selection model: a chosen stop that the gradient
    /// shown does not have, left by a longer one, is the first stop, in the
    /// body and in the menu. One that it has stays, and so does none (-1).
    #[test]
    fn a_chosen_stop_beyond_the_gradient_shown_is_the_first() {
        for selected in [true, false] {
            for (chosen, shown) in [(4, 0), (2, 0), (1, 1), (0, 0), (-1, -1)] {
                let mut st = radial_state(selected);
                st.gradient_panel.selected_stop_index = chosen;
                let body = panel_body_eval_ctx_for(&st, GRADIENT_PANEL).expect("the body context");
                let menu = crate::panels::panel_menu::panel_menu_ctx(GRADIENT_PANEL, &st);
                for ctx in [body, menu] {
                    assert_eq!(ctx["panel"]["stops"].as_array().map(Vec::len), Some(2));
                    assert_eq!(ctx["panel"]["selected_stop_index"], json!(shown), "{chosen}, selected: {selected}");
                }
            }
        }
    }

    /// Nothing selected: the table stands, as in the engine.
    #[test]
    fn with_nothing_selected_the_gradient_body_keeps_the_table() {
        let mut st = radial_state(false);
        st.panel_state.insert(GRADIENT_PANEL.to_string(),
            serde_json::Map::from_iter([("dither".to_string(), json!(true))]));
        let ctx = panel_body_eval_ctx_for(&st, GRADIENT_PANEL).expect("the body context");
        assert_eq!(ctx["panel"]["dither"], json!(true));
        assert_eq!(ctx["panel"]["type"], json!("linear"), "the declared default");
    }
}

/// WORKSPACE.md "A Group's Tab Bar": the grip, the chevron and the menu button
/// are always whole; the tab labels shrink and are cut with an ellipsis; the
/// bar never scrolls sideways. Measured on main 295f6259 (row 66): every
/// 3-tab group's chevron and menu button sat 22-33 px past a 238 px dock,
/// reachable only by scrolling the bar.
#[cfg(test)]
mod tab_bar_fit_tests {
    use super::*;

    fn decls(style: &str) -> Vec<(String, String)> {
        style.split(';').filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        }).collect()
    }

    fn get(style: &str, key: &str) -> Option<String> {
        decls(style).into_iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    #[test]
    fn the_tab_bar_never_scrolls_sideways() {
        let s = tab_bar_style("1px solid #000");
        assert_eq!(get(&s, "overflow-x").as_deref(), Some("hidden"), "{s}");
    }

    #[test]
    fn the_grip_chevron_and_menu_button_never_shrink() {
        for (name, s) in [("grip", tab_bar_grip_style()), ("chevron", tab_bar_chevron_style()), ("menu", tab_bar_menu_style())] {
            assert_eq!(get(&s, "flex-shrink").as_deref(), Some("0"), "{name}: {s}");
        }
    }

    #[test]
    fn a_tab_shrinks_below_its_label() {
        let s = tab_style("bold", "#111", "2px solid #111", "");
        assert_eq!(get(&s, "min-width").as_deref(), Some("0"), "{s}");
        assert_eq!(get(&s, "flex-shrink").as_deref(), Some("1"), "{s}");
        assert_eq!(get(&s, "display").as_deref(), Some("flex"), "the label and the close mark sit side by side: {s}");
    }

    #[test]
    fn a_cut_label_ends_in_an_ellipsis() {
        let s = tab_label_style();
        assert_eq!(get(&s, "text-overflow").as_deref(), Some("ellipsis"), "{s}");
        assert_eq!(get(&s, "white-space").as_deref(), Some("nowrap"), "{s}");
        assert_eq!(get(&s, "overflow").as_deref(), Some("hidden"), "{s}");
        assert_eq!(get(&s, "min-width").as_deref(), Some("0"), "{s}");
    }

    #[test]
    fn the_close_mark_never_shrinks() {
        let s = tab_close_style();
        assert_eq!(get(&s, "flex-shrink").as_deref(), Some("0"), "{s}");
    }
}

#[cfg(test)]
mod scope_size_tests {
    use super::*;

    fn with_shapes(n: usize) -> AppState {
        let shapes: String = (0..n).map(|i| format!(r#"<rect x="{i}" width="9" height="9" fill="red"/>"#)).collect();
        let mut doc = crate::geometry::svg::open_svg_document(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 90 90"><g>{shapes}</g></svg>"#));
        doc.selection = (0..n).map(|i| crate::document::document::ElementSelection::all(vec![0, i])).collect();
        let mut st = AppState::new();
        st.tabs.clear();
        st.add_tab(crate::workspace::app_state::TabState::with_model(crate::document::model::Model::new(doc, None)));
        st
    }

    /// WHAT A PANEL READS DOES NOT GROW WITH THE DRAWING, nor with what is
    /// selected in it (each shape here is), but for the panel whose spec names
    /// the keys that hold every element. Every panel had them until
    /// 2026-12-18, and the scope was copied for each widget and handler (row 566).
    #[test]
    fn only_a_panel_that_names_the_elements_is_given_them() {
        let ws = Workspace::load().expect("workspace");
        let (few, many) = (with_shapes(5), with_shapes(400));
        let size = |st: &AppState, id: &str| panel_body_eval_ctx_for(st, id).expect("a scope").to_string().len();
        let mut grown = Vec::new();
        for kind in crate::workspace::workspace::PanelKind::ALL {
            let id = panel_kind_to_content_id(*kind);
            if size(&many, id) > size(&few, id) + 400 { grown.push(id); }
            for key in ["element_tree", "top_level_layers", "element_selection"] {
                let named = ws.panel(id).is_some_and(|p| panel_needs_document_key(&p.to_string(), key));
                assert_eq!(panel_body_eval_ctx_for(&many, id).unwrap()["active_document"].get(key).is_some(), named, "{id} {key}");
            }
        }
        assert_eq!(grown, ["layers_panel_content"]);
    }

    /// Row 577: driving the web's real `DockGroupsView -> MemoYamlElement ->
    /// render_tree_view` pipeline in a Dioxus `VirtualDom`. Changing a layer's
    /// opacity, a shape's opacity, or a shape's fill must redraw the Layers
    /// panel thumbnails (both the edited element's row and its parent layer's
    /// row), even when the edited element is not selected.
    #[test]
    fn layers_thumbnails_redraw_when_layer_or_shape_look_changes() {
        use dioxus::dioxus_core::{AttributeValue, ElementId, Template, VirtualDom, WriteMutations};
        use crate::geometry::element::{Color, Fill};
        use crate::workspace::workspace::PanelKind;

        #[derive(Default)]
        struct HtmlCollector {
            svg_updates: Vec<String>,
        }
        impl WriteMutations for HtmlCollector {
            fn append_children(&mut self, _: ElementId, _: usize) {}
            fn assign_node_id(&mut self, _: &'static [u8], _: ElementId) {}
            fn create_placeholder(&mut self, _: ElementId) {}
            fn create_text_node(&mut self, _: &str, _: ElementId) {}
            fn load_template(&mut self, _: Template, _: usize, _: ElementId) {}
            fn replace_node_with(&mut self, _: ElementId, _: usize) {}
            fn replace_placeholder_with_nodes(&mut self, _: &'static [u8], _: usize) {}
            fn insert_nodes_after(&mut self, _: ElementId, _: usize) {}
            fn insert_nodes_before(&mut self, _: ElementId, _: usize) {}
            fn set_attribute(&mut self, name: &'static str, _: Option<&'static str>, value: &AttributeValue, _: ElementId) {
                if name == "dangerous_inner_html" {
                    if let AttributeValue::Text(s) = value {
                        if s.contains("xmlns:jas=") {
                            self.svg_updates.push(s.clone());
                        }
                    }
                }
            }
            fn set_node_text(&mut self, _: &str, _: ElementId) {}
            fn create_event_listener(&mut self, _: &'static str, _: ElementId) {}
            fn remove_event_listener(&mut self, _: &'static str, _: ElementId) {}
            fn remove_node(&mut self, _: ElementId) {}
            fn push_root(&mut self, _: ElementId) {}
        }

        let doc = crate::geometry::svg::open_svg_document(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><g inkscape:groupmode="layer" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" inkscape:label="L1"><rect x="10" y="10" width="40" height="40" fill="#ff0000" stroke="none"/></g></svg>"##,
        );
        let mut st = AppState::new();
        st.tabs.clear();
        st.add_tab(crate::workspace::app_state::TabState::with_model(
            crate::document::model::Model::new(doc, None),
        ));
        // Keep only the Layers panel active on the right dock so DockGroupsView
        // renders layers_panel_content through MemoYamlElement.
        st.workspace_layout.show_panel(PanelKind::Layers);
        let app: Rc<RefCell<AppState>> = Rc::new(RefCell::new(st));
        let rev_holder: Rc<RefCell<Option<Signal<u64>>>> = Rc::new(RefCell::new(None));

        #[derive(Clone, Props)]
        struct HarnessProps {
            app: Rc<RefCell<AppState>>,
            rev_holder: Rc<RefCell<Option<Signal<u64>>>>,
        }
        impl PartialEq for HarnessProps {
            fn eq(&self, other: &Self) -> bool {
                Rc::ptr_eq(&self.app, &other.app)
            }
        }

        #[component]
        fn Harness(props: HarnessProps) -> Element {
            let revision = use_signal(|| 0u64);
            *props.rev_holder.borrow_mut() = Some(revision);
            let act_fn: Rc<RefCell<dyn FnMut(Box<dyn FnOnce(&mut AppState)>)>> =
                Rc::new(RefCell::new(|_: Box<dyn FnOnce(&mut AppState)>| {}));
            use_context_provider(|| Act(act_fn));
            use_context_provider(|| props.app.clone());
            use_context_provider(|| revision);
            let drag_source = use_signal(|| None);
            let drop_target = use_signal(|| None);
            let was_dropped = use_signal(|| false);
            let last_drag_pos = use_signal(|| (0.0f64, 0.0f64));
            let title_drag = use_signal(|| None);
            let layout_revision = use_signal(|| 0u64);
            use_context_provider(|| DragState {
                drag_source, drop_target, was_dropped, last_drag_pos, title_drag, layout_revision,
            });
            let yaml_dialog = use_signal(|| None);
            use_context_provider(|| crate::interpreter::dialog_view::DialogCtx(yaml_dialog));
            use_context_provider(|| crate::interpreter::timer::TimerCtx(
                Rc::new(RefCell::new(std::collections::HashMap::new())),
            ));
            let panel_menu = use_signal(|| None);
            use_context_provider(|| PanelMenuState { open: panel_menu });
            let open_menu = use_signal(|| None);
            use_context_provider(|| MenuBarState { open_menu });
            rsx! {
                DockGroupsView { edge: DockEdge::Right }
            }
        }

        let mut vdom = VirtualDom::new_with_props(
            Harness,
            HarnessProps { app: app.clone(), rev_holder: rev_holder.clone() },
        );
        let mut col = HtmlCollector::default();
        vdom.rebuild(&mut col);
        assert!(
            col.svg_updates.len() >= 2,
            "initial render must emit both layer and shape thumbnails, got {}",
            col.svg_updates.len()
        );
        assert!(
            col.svg_updates.iter().any(|s| s.contains("#ff0000") || s.contains("rgb(255,0,0)")),
            "initial thumbnails show the red rect, got: {:?}",
            col.svg_updates
        );

        let bump = |vdom: &VirtualDom| {
            let mut sig = rev_holder.borrow().expect("revision signal");
            vdom.in_runtime(|| {
                sig += 1;
            });
        };

        // Warm up once so is_modified is already true before testing
        // look-only changes (as in any already-edited document).
        {
            let mut st = app.borrow_mut();
            let model = &mut st.tab_mut().unwrap().model;
            let mut next = model.document().clone();
            next.layers[0].common_mut().opacity = 0.9;
            model.edit_document(next);
        }
        bump(&vdom);
        vdom.render_immediate(&mut col);
        // 1. Change layer opacity (unselected) — layer thumbnail must redraw.
        {
            let mut st = app.borrow_mut();
            let model = &mut st.tab_mut().unwrap().model;
            let mut next = model.document().clone();
            next.layers[0].common_mut().opacity = 0.5;
            model.edit_document(next);
        }
        col.svg_updates.clear();
        bump(&vdom);
        vdom.render_immediate(&mut col);
        assert!(
            col.svg_updates.iter().any(|s| s.contains("opacity=\"0.5\"")),
            "layer thumbnail must redraw with opacity=\"0.5\" when layer opacity changes; updates={:?}",
            col.svg_updates
        );

        // 2. Change shape opacity (unselected) — both shape and parent layer thumbnails redraw.
        {
            let mut st = app.borrow_mut();
            let model = &mut st.tab_mut().unwrap().model;
            let mut next = model.document().clone();
            if let crate::geometry::element::Element::Layer(l) = &mut next.layers[0] {
                let mut child = (*l.children[0]).clone();
                child.common_mut().opacity = 0.25;
                l.children[0] = Rc::new(child);
            }
            model.edit_document(next);
        }
        col.svg_updates.clear();
        bump(&vdom);
        vdom.render_immediate(&mut col);
        let with_shape_op = col.svg_updates.iter().filter(|s| s.contains("opacity=\"0.25\"")).count();
        assert!(
            with_shape_op >= 2,
            "shape and parent layer thumbnails must redraw with opacity=\"0.25\"; got {with_shape_op} in {:?}",
            col.svg_updates
        );

        // 3. Change shape fill (unselected) — both shape and parent layer thumbnails redraw.
        {
            let mut st = app.borrow_mut();
            let model = &mut st.tab_mut().unwrap().model;
            let mut next = model.document().clone();
            if let crate::geometry::element::Element::Layer(l) = &mut next.layers[0] {
                let mut child = (*l.children[0]).clone();
                if let crate::geometry::element::Element::Rect(r) = &mut child {
                    r.fill = Some(Fill::new(Color::rgb(0.0, 1.0, 0.0)));
                }
                l.children[0] = Rc::new(child);
            }
            model.edit_document(next);
        }
        col.svg_updates.clear();
        bump(&vdom);
        vdom.render_immediate(&mut col);
        let with_green = col.svg_updates.iter().filter(|s| s.contains("#00ff00") || s.contains("rgb(0,255,0)")).count();
        assert!(
            with_green >= 2,
            "shape and parent layer thumbnails must redraw with green fill; got {with_green} in {:?}",
            col.svg_updates
        );

        // 4. Preview a layer opacity change inside a transaction and abort it —
        // abort_txn must bump generation so MemoYamlElement redraws the thumbnail
        // back to the pre-transaction look instead of leaving it stuck at 0.1.
        {
            let mut st = app.borrow_mut();
            let model = &mut st.tab_mut().unwrap().model;
            model.begin_txn();
            let mut next = model.document().clone();
            next.layers[0].common_mut().opacity = 0.1;
            model.set_document(next);
        }
        col.svg_updates.clear();
        bump(&vdom);
        vdom.render_immediate(&mut col);
        assert!(
            col.svg_updates.iter().any(|s| s.contains("opacity=\"0.1\"")),
            "preview inside txn draws opacity=\"0.1\""
        );
        {
            let mut st = app.borrow_mut();
            st.tab_mut().unwrap().model.abort_txn();
        }
        col.svg_updates.clear();
        bump(&vdom);
        vdom.render_immediate(&mut col);
        assert!(
            col.svg_updates.iter().any(|s| s.contains("opacity=\"0.5\"") && !s.contains("opacity=\"0.1\"")),
            "abort_txn must redraw the layer thumbnail back to opacity=\"0.5\"; updates={:?}",
            col.svg_updates
        );
    }

    /// Row 577: `element_at(...)` reads `active_document.top_level_layers`
    /// without the spec literally spelling `top_level_layers`.
    #[test]
    fn element_at_in_a_panel_spec_receives_top_level_layers() {
        // The panels are the test's own, so `document_view_for` itself reads
        // them: the filter under test is the one the app runs.
        let data: &'static serde_json::Value = Box::leak(Box::new(serde_json::json!({"panels": {
            "row577_calls_element_at": {"bind": {"label": "{{element_at(path(0)).name}}"}},
            "row577_names_nothing": {"bind": {"label": "{{active_document.title}}"}},
        }})));
        let ws = Workspace::from_static(data);
        let view = serde_json::json!({
            "element_tree": [],
            "top_level_layers": [{"name": "L1"}],
            "element_selection": [],
            "title": "Doc"
        });
        let filtered = document_view_for("row577_calls_element_at", &ws, &view);
        assert!(
            filtered.get("top_level_layers").is_some(),
            "a panel spec calling element_at(...) must receive top_level_layers, got: {filtered}"
        );
        assert!(filtered.get("element_tree").is_none(), "{filtered}");
        assert!(filtered.get("element_selection").is_none(), "{filtered}");
        // The control: a spec that neither names the key nor calls element_at
        // does not get it, so the arm above is not a filter that keeps all.
        let plain = document_view_for("row577_names_nothing", &ws, &view);
        assert_eq!(plain, serde_json::json!({"title": "Doc"}), "a spec that needs none of them gets none");
    }
}
