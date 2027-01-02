//! The Character panel's field-scoped apply law, hosted without a web
//! dependency (FB wave 2b, W2b-6).
//!
//! ⛔ **THIS MODULE IS A MOVE, NOT A REWRITE.** Every item below came out of
//! `workspace/app_state.rs` unchanged except for its visibility, and
//! `app_state` re-exports them all, so there is exactly ONE copy of the
//! character law in Rust. The wave-2b block warns that *"a half-lifted host is
//! worse than none — it is a SECOND COPY of the rules"*; a move with
//! re-exports is the shape that cannot become one.
//!
//! **WHY IT MOVED.** `workspace/mod.rs:39` carries `#[cfg(feature = "web")]`
//! on `app_state`, so the entire character law — the field → group table, the
//! sibling rules, the attribute writer — was unreachable from the engine. That
//! is the COLORTIERS shape: a law that both ports already obey, that one port
//! cannot call. Nothing here changes what the law SAYS; the 2026-09-18 census
//! measured the field → group table as identical in all three implementations
//! (reference 18 · Rust 18 · Swift 18, every pairwise difference NONE), so
//! this node is about REACHABILITY and not about behaviour.
//!
//! **WHAT DID NOT MOVE, AND THE BOUNDARY IS DELIBERATE.**
//! `AppState::apply_character_panel_to_selection` keeps its two
//! session-dependent routes (the next-typed-character override and the
//! per-range tspan write): both read the active tool's edit session, which is
//! web/UI state the engine does not have. `character_panel_post_write` also
//! stays web-side — its own docstring says it is display-only, it bumps the
//! PANEL's Leading field and never the document. Dragging either across would
//! couple this module to a struct the engine has no instance of, which is the
//! gate problem re-created one level down.
//!
//! The reference states the same table in
//! `workspace_interpreter/character_law.py`; Swift implements it in
//! `CharacterPanelSync.swift`. See `transcripts/CHARACTER.md`, "The
//! field-scoped apply law".

use crate::geometry::tspan::parse_pt;

// ── Text formatting and parsing the character law needs ───────────────
// These moved with it: they were `pub(crate)` in the web-gated `app_state`
// and are used by nothing outside this law and its panel display.
/// Format a number for CSS length/value output: integers have no
/// decimal, fractions drop trailing zeros. Matches the visual form
/// users expect in a vector illustration application's numeric fields
/// (e.g. `14.4pt`, `0.025em`, `5pt`).
pub fn fmt_num(n: f64) -> String {
    if n == n.trunc() {
        format!("{}", n as i64)
    } else {
        let s = format!("{:.4}", n);
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" { "0".to_string() } else { trimmed.to_string() }
    }
}
/// Parse a Character-panel Style name into the `(font_weight,
/// font_style)` pair used on Text / TextPath elements. Returns `None`
/// for names the parser doesn't recognise — callers should leave the
/// existing weight/style alone in that case.
pub fn parse_style_name(name: &str) -> Option<(String, String)> {
    match name.trim() {
        "Regular" => Some(("normal".into(), "normal".into())),
        "Italic" => Some(("normal".into(), "italic".into())),
        "Bold" => Some(("bold".into(), "normal".into())),
        "Bold Italic" | "Italic Bold" => Some(("bold".into(), "italic".into())),
        _ => None,
    }
}
/// Inverse of `text_decoration_from_flags` — extract the two flags from
/// a `text-decoration` string. Whitespace-split so "underline
/// line-through", "line-through underline", and mixed-case input all
/// round-trip cleanly through the Character panel's Underline /
/// Strikethrough toggles.
pub fn text_decoration_flags(td: &str) -> (bool, bool) {
    let mut underline = false;
    let mut strikethrough = false;
    for tok in td.split_whitespace() {
        match tok {
            "underline" => underline = true,
            "line-through" => strikethrough = true,
            _ => {}
        }
    }
    (underline, strikethrough)
}

/// Build the CSS `text-decoration` value from two independent flags.
/// Combines them in a stable alphabetical order — matches what the SVG
/// serializer already emits for tspan text_decoration arrays.
pub fn text_decoration_from_flags(underline: bool, strikethrough: bool) -> String {
    match (underline, strikethrough) {
        (true, true) => "line-through underline".to_string(),
        (true, false) => "underline".to_string(),
        (false, true) => "line-through".to_string(),
        (false, false) => String::new(),
    }
}

/// Update only `underline` and `line-through` in `existing`, keeping any
/// foreign tokens (e.g. `overline`) in their original order.
pub fn text_decoration_with_flags(existing: &str, underline: bool, strikethrough: bool) -> String {
    let mut parts: Vec<&str> = existing
        .split_whitespace()
        .filter(|tok| !matches!(*tok, "none" | "underline" | "line-through"))
        .collect();
    if strikethrough {
        parts.push("line-through");
    }
    if underline {
        parts.push("underline");
    }
    parts.join(" ")
}

/// Whether `bs` is empty or a form the Character panel can read back
/// (`baseline`, `super`, `sub`, or a pt/bare number).
pub fn is_known_baseline_shift(bs: &str) -> bool {
    let val = bs.trim();
    matches!(val, "" | "baseline" | "super" | "sub") || parse_pt(val).is_some()
}

/// Character panel state fields — mirror the panel-local state
/// declared in `workspace/panels/character.yaml`. Written to by the
/// renderer when the user edits a Character panel control; read by
/// `apply_character_panel_to_selection` to push the attributes onto
/// the selected Text / TextPath element via
/// `Controller::set_character_attribute`.
#[derive(Debug, Clone)]
pub struct CharacterPanelState {
    pub font_family: String,
    pub style_name: String,
    pub font_size: f64,
    pub leading: f64,
    /// Kerning — accepts named modes `Auto` / `Optical` / `Metrics`
    /// (stored verbatim, pass through to the element attribute), or a
    /// numeric string in 1/1000 em (e.g. `"25"`). Empty / `"0"` /
    /// `"Auto"` all round-trip to an empty element attribute, matching
    /// the identity-omission rule.
    pub kerning: String,
    pub tracking: f64,
    pub vertical_scale: f64,
    pub horizontal_scale: f64,
    pub baseline_shift: f64,
    pub character_rotation: f64,
    pub all_caps: bool,
    pub small_caps: bool,
    pub superscript: bool,
    pub subscript: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub language: String,
    pub anti_aliasing: String,
    pub no_break: bool,
    pub snap_to_glyph_visible: bool,
    pub snap_baseline: bool,
    pub snap_x_height: bool,
    pub snap_glyph_bounds: bool,
    pub snap_proximity_guides: bool,
    pub snap_angular_guides: bool,
    pub snap_anchor_point: bool,
}
impl Default for CharacterPanelState {
    fn default() -> Self {
        Self {
            font_family: "sans-serif".into(),
            style_name: "Regular".into(),
            font_size: 12.0,
            leading: 14.4,
            // "Auto" — the workspace-declared default, not an empty string.
            // Both spell the same element attribute (`kerning_attr` maps ""
            // and "Auto" to empty alike), which is why the drift survived
            // unnoticed until `character_panel_defaults_match_the_workspace`
            // compared the struct against the bundle; the DISPLAY told them
            // apart, showing a blank Kerning combo with no selection where
            // the other two ports showed "Auto".
            kerning: "Auto".into(),
            tracking: 0.0,
            vertical_scale: 100.0,
            horizontal_scale: 100.0,
            baseline_shift: 0.0,
            character_rotation: 0.0,
            all_caps: false,
            small_caps: false,
            superscript: false,
            subscript: false,
            underline: false,
            strikethrough: false,
            language: "en".into(),
            anti_aliasing: "Sharp".into(),
            no_break: false,
            snap_to_glyph_visible: true,
            snap_baseline: false,
            snap_x_height: false,
            snap_glyph_bounds: false,
            snap_proximity_guides: false,
            snap_angular_guides: false,
            snap_anchor_point: false,
        }
    }
}

/// Which of the CASE group's two toggles the user committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseField {
    AllCaps,
    SmallCaps,
}
/// Which of the DECORATION group's two toggles the user committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorationField {
    Underline,
    Strikethrough,
}
/// Which of the BASELINE_SHIFT group's three fields the user committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineField {
    /// The numeric Baseline Shift input.
    Number,
    Superscript,
    Subscript,
}
/// The character attributes ONE Character-panel field owns.
///
/// A panel edit must write only the group it touched and preserve every
/// other attribute from the element (see
/// `AppState::apply_character_panel_to_selection`). Fields that move
/// together stay in one group, and only where that is forced:
///
/// - `Style` is one dropdown naming a `font_weight` + `font_style` PAIR;
///   there is no control that moves the weight without the style.
/// - `Case` is the All Caps / Small Caps pair, whose mutual exclusion can
///   only be expressed by writing `text_transform` and `font_variant`
///   together — turning All Caps ON must clear a small-caps variant.
/// - `Decoration` is the Underline / Strikethrough pair feeding ONE CSS
///   token list, which cannot be written a token at a time.
///
/// The three groups fed by MORE THAN ONE panel field carry which field the
/// user committed, because that is what decides where the OTHER fields of
/// the group are read from: the committed one comes from panel state, its
/// siblings from THE ELEMENT (see `character_with_group`). The remaining
/// twelve groups have one field each, so there is nothing to tag.
///
/// The two glyph scales are deliberately SEPARATE groups (as the Stroke
/// law's two arrowhead scales are), and `FontSize` owns only the size —
/// never the leading, because Auto leading is an ABSENT `line-height` and
/// preserving it keeps Auto alive across a size change.
///
/// Mirrors the reference `CHARACTER_EDIT_GROUPS` + `MULTI_FIELD_GROUPS`
/// (`workspace_interpreter/character_law.py`), which states the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterEditGroup {
    FontFamily,
    Style,
    FontSize,
    Leading,
    Kerning,
    Tracking,
    VerticalScale,
    HorizontalScale,
    BaselineShift(BaselineField),
    Rotation,
    Case(CaseField),
    Decoration(DecorationField),
    Language,
    AaMode,
    /// No Break. A text has no such attribute: only its pieces hold it.
    NoBreak,
}
impl CharacterEditGroup {
    /// Map a Character-panel field key to the group it owns. `None` means
    /// the key owns no element attribute, so editing it writes nothing to
    /// the selection.
    ///
    /// Unlike the Stroke panel there is no flat-global spelling to
    /// normalize: every Character control binds `panel.<field>` only
    /// (`workspace/panels/character.yaml`).
    pub fn from_field(key: &str) -> Option<Self> {
        Some(match key {
            "font_family" => Self::FontFamily,
            "style_name" => Self::Style,
            "font_size" => Self::FontSize,
            "leading" => Self::Leading,
            "kerning" => Self::Kerning,
            "tracking" => Self::Tracking,
            "vertical_scale" => Self::VerticalScale,
            "horizontal_scale" => Self::HorizontalScale,
            // Three fields, one attribute: the two the user did NOT commit
            // are read from the element, and the committed one wins any
            // conflict with them.
            "baseline_shift" => Self::BaselineShift(BaselineField::Number),
            "superscript" => Self::BaselineShift(BaselineField::Superscript),
            "subscript" => Self::BaselineShift(BaselineField::Subscript),
            "character_rotation" => Self::Rotation,
            "all_caps" => Self::Case(CaseField::AllCaps),
            "small_caps" => Self::Case(CaseField::SmallCaps),
            "underline" => Self::Decoration(DecorationField::Underline),
            "strikethrough" => Self::Decoration(DecorationField::Strikethrough),
            "language" => Self::Language,
            "anti_aliasing" => Self::AaMode,
            "no_break" => Self::NoBreak,
            // The seven snap_* flags and the section-visibility flags are
            // UI-only state: toggling one must not push an undo step that
            // changes nothing.
            _ => return None,
        })
    }
}
/// The character attributes a Character-panel edit can reach, lifted out
/// of a Text / TextPath element as a flat record.
///
/// The two element types carry the same sixteen fields; this record is the
/// shared shape the field-scoped law operates on, so `character_with_group`
/// can be a pure function the conformance corpus drives directly. Names are
/// the element's own (SVG / CSS) names, not panel field names.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterAttrs {
    pub font_family: String,
    pub font_size: f64,
    pub font_weight: String,
    pub font_style: String,
    pub text_decoration: String,
    pub text_transform: String,
    pub font_variant: String,
    pub baseline_shift: String,
    pub line_height: String,
    pub letter_spacing: String,
    pub xml_lang: String,
    pub aa_mode: String,
    pub rotate: String,
    pub horizontal_scale: String,
    pub vertical_scale: String,
    pub kerning: String,
    /// Whether every piece with letters has No Break; the element itself has
    /// no such attribute.
    pub no_break: bool,
}

/// Whether all letters have No Break: what a whole text shows of it.
pub fn every_letter_held(pieces: &[crate::geometry::tspan::Tspan]) -> bool {
    let mut held = pieces.iter().filter(|t| !t.content.is_empty())
        .map(|t| t.jas_no_break == Some(true)).peekable();
    held.peek().is_some() && held.all(|h| h)
}

/// Lift / lower the sixteen character attributes for either text element
/// type. `TextElem` and `TextPathElem` declare the same field names, so
/// one macro body serves both without a trait.
macro_rules! character_attrs_for {
    ($e:expr) => {
        CharacterAttrs {
            font_family: $e.font_family.clone(),
            font_size: $e.font_size,
            font_weight: $e.font_weight.clone(),
            font_style: $e.font_style.clone(),
            text_decoration: $e.text_decoration.clone(),
            text_transform: $e.text_transform.clone(),
            font_variant: $e.font_variant.clone(),
            baseline_shift: $e.baseline_shift.clone(),
            line_height: $e.line_height.clone(),
            letter_spacing: $e.letter_spacing.clone(),
            xml_lang: $e.xml_lang.clone(),
            aa_mode: $e.aa_mode.clone(),
            rotate: $e.rotate.clone(),
            horizontal_scale: $e.horizontal_scale.clone(),
            vertical_scale: $e.vertical_scale.clone(),
            kerning: $e.kerning.clone(),
            no_break: $crate::interpreter::character_host::every_letter_held(&$e.tspans),
        }
    };
}
/// An element's sixteen character attributes, or `None` when it is not a
/// Text / TextPath. The function form of `character_attrs_for!`, for callers
/// that hold an `Element` rather than one of the two concrete types.
pub fn character_attrs_of(
    elem: &crate::geometry::element::Element,
) -> Option<CharacterAttrs> {
    use crate::geometry::element::Element;
    match elem {
        Element::Text(t) => Some(character_attrs_for!(t)),
        Element::TextPath(tp) => Some(character_attrs_for!(tp)),
        _ => None,
    }
}
macro_rules! set_character_attrs {
    ($e:expr, $a:expr) => {{
        $e.font_family = $a.font_family.clone();
        $e.font_size = $a.font_size;
        $e.font_weight = $a.font_weight.clone();
        $e.font_style = $a.font_style.clone();
        $e.text_decoration = $a.text_decoration.clone();
        $e.text_transform = $a.text_transform.clone();
        $e.font_variant = $a.font_variant.clone();
        $e.baseline_shift = $a.baseline_shift.clone();
        $e.line_height = $a.line_height.clone();
        $e.letter_spacing = $a.letter_spacing.clone();
        $e.xml_lang = $a.xml_lang.clone();
        $e.aa_mode = $a.aa_mode.clone();
        $e.rotate = $a.rotate.clone();
        $e.horizontal_scale = $a.horizontal_scale.clone();
        $e.vertical_scale = $a.vertical_scale.clone();
        $e.kerning = $a.kerning.clone();
    }};
}
/// The element's `kerning` attribute for a Kerning combo entry. Named
/// modes pass through verbatim; a numeric entry is 1/1000 em and
/// serialises to `"{N}em"`. Empty / `"0"` / `"Auto"` all round-trip to an
/// empty attribute, since Auto is the element default.
pub fn kerning_attr(raw: &str) -> String {
    match raw.trim() {
        "" | "0" | "Auto" => String::new(),
        "Optical" | "Metrics" => raw.trim().to_string(),
        other => match other.parse::<f64>() {
            Ok(n) if n == 0.0 => String::new(),
            Ok(n) => {
                let em = fmt_num(n / 1000.0);
                if em == "0" { String::new() } else { format!("{em}em") }
            }
            Err(_) => String::new(),
        },
    }
}
// ── the law on a part of a text: a range, and the letter typed next ──
//
// The reference states it (`character_law.py`, the same names): a piece is
// asked by the law of a whole text, with its own settings laid over the
// text's for the base. So each piece supplies its own siblings.

/// The settings a piece is drawn with: its own, and the text's where it has
/// none.
pub fn attrs_over(base: &CharacterAttrs, t: &crate::geometry::tspan::Tspan) -> CharacterAttrs {
    let mut a = base.clone();
    let unit = |n: f64, u: &str| match fmt_num(n).as_str() {
        "0" => String::new(),
        word => format!("{word}{u}"),
    };
    if let Some(v) = &t.font_family { a.font_family = v.clone(); }
    if let Some(v) = t.font_size { a.font_size = v; }
    if let Some(v) = &t.font_weight { a.font_weight = v.clone(); }
    if let Some(v) = &t.font_style { a.font_style = v.clone(); }
    if let Some(v) = &t.text_decoration { a.text_decoration = v.join(" "); }
    if let Some(v) = &t.text_transform { a.text_transform = v.clone(); }
    if let Some(v) = &t.font_variant { a.font_variant = v.clone(); }
    match t.jas_script.as_deref() {
        Some(word @ ("super" | "sub")) => a.baseline_shift = word.into(),
        Some("none") => a.baseline_shift = unit(t.baseline_shift.unwrap_or(0.0), "pt"),
        _ => if let Some(v) = t.baseline_shift { a.baseline_shift = unit(v, "pt"); },
    }
    let percent = |v: f64| match fmt_num(v).as_str() { "100" => String::new(), word => word.into() };
    if let Some(v) = t.horizontal_scale { a.horizontal_scale = percent(v); }
    if let Some(v) = t.vertical_scale { a.vertical_scale = percent(v); }
    if let Some(v) = &t.jas_kerning_mode { a.kerning = v.clone(); }
    if let Some(v) = t.line_height { a.line_height = format!("{}pt", fmt_num(v)); }
    if let Some(v) = t.letter_spacing { a.letter_spacing = unit(v, "em"); }
    if let Some(v) = t.rotate { a.rotate = unit(v, ""); }
    if let Some(v) = &t.xml_lang { a.xml_lang = v.clone(); }
    if let Some(v) = &t.jas_aa_mode { a.aa_mode = v.clone(); }
    if let Some(v) = t.jas_no_break { a.no_break = v; }
    a
}

/// Write on `t` what a press of `group` gives a piece drawn with `drawn`.
/// Nothing of another group is touched, and a setting equal to the text's is
/// written too: `identity_omit_tspan` takes it out where the text is known.
///
/// A shift the panel can not read stays as it is. Any other says both where the
/// piece stands by itself and its number, so that what waits at a caret has the
/// last word over the piece the letter joins.
pub fn press_on_piece(
    t: &mut crate::geometry::tspan::Tspan, drawn: CharacterAttrs,
    cp: &CharacterPanelState, group: CharacterEditGroup,
) {
    use crate::geometry::tspan::{parse_em_as_thousandths, parse_pt};
    use CharacterEditGroup as G;
    let a = character_with_group(drawn, cp, group);
    match group {
        G::FontFamily => t.font_family = Some(a.font_family),
        G::Style => { t.font_weight = Some(a.font_weight); t.font_style = Some(a.font_style); }
        G::FontSize => t.font_size = Some(a.font_size),
        G::Leading => t.line_height = Some(parse_pt(&a.line_height).unwrap_or(a.font_size * 1.2)),
        G::Tracking => t.letter_spacing =
            Some(parse_em_as_thousandths(&a.letter_spacing).unwrap_or(0.0) / 1000.0),
        G::BaselineShift(_) => match a.baseline_shift.as_str() {
            word @ ("super" | "sub") => { t.jas_script = Some(word.into()); t.baseline_shift = Some(0.0); }
            word => if let Some(n) = if word.is_empty() { Some(0.0) } else { parse_pt(word) } {
                t.jas_script = Some("none".into());
                t.baseline_shift = Some(n);
            },
        },
        G::Rotation => t.rotate = Some(a.rotate.parse().unwrap_or(0.0)),
        G::Case(_) => { t.text_transform = Some(a.text_transform); t.font_variant = Some(a.font_variant); }
        G::Decoration(_) => t.text_decoration =
            Some(a.text_decoration.split_whitespace().map(String::from).collect()),
        G::Language => t.xml_lang = Some(a.xml_lang),
        G::AaMode => t.jas_aa_mode = Some(a.aa_mode),
        G::NoBreak => t.jas_no_break = Some(a.no_break),
        G::Kerning => t.jas_kerning_mode = Some(a.kerning),
        G::VerticalScale => t.vertical_scale = Some(a.vertical_scale.parse().unwrap_or(100.0)),
        G::HorizontalScale => t.horizontal_scale = Some(a.horizontal_scale.parse().unwrap_or(100.0)),
    }
}

/// Reset Panel on a piece: every value the panel can write on it, plain. As
/// after a press, `identity_omit_tspan` takes out what is the text's.
pub fn plain_piece(t: &mut crate::geometry::tspan::Tspan) {
    t.font_family = Some("sans-serif".into());
    t.font_size = Some(12.0);
    t.font_weight = Some("normal".into());
    t.font_style = Some("normal".into());
    t.text_decoration = Some(Vec::new());
    t.text_transform = Some(String::new());
    t.font_variant = Some(String::new());
    t.baseline_shift = Some(0.0);
    t.line_height = Some(12.0 * 1.2);
    t.letter_spacing = Some(0.0);
    t.rotate = Some(0.0);
    t.xml_lang = Some(String::new());
    t.jas_aa_mode = Some(String::new());
    t.jas_no_break = Some(false);
    t.jas_script = Some("none".into());
    t.jas_kerning_mode = Some(String::new());
    t.horizontal_scale = Some(100.0);
    t.vertical_scale = Some(100.0);
}

/// The attributes of a text about which the panel says nothing.
pub fn plain_attrs() -> CharacterAttrs {
    CharacterAttrs {
        font_family: "sans-serif".into(),
        font_size: 12.0,
        font_weight: "normal".into(),
        font_style: "normal".into(),
        text_decoration: String::new(),
        text_transform: String::new(),
        font_variant: String::new(),
        baseline_shift: String::new(),
        line_height: String::new(),
        letter_spacing: String::new(),
        xml_lang: String::new(),
        aa_mode: String::new(),
        rotate: String::new(),
        horizontal_scale: String::new(),
        vertical_scale: String::new(),
        kerning: String::new(),
        no_break: false,
    }
}

/// The piece a letter typed at `at` becomes part of, as
/// `tspan::reconcile_content` decides it: between two, the one before the caret.
pub fn piece_a_letter_joins(
    pieces: &[crate::geometry::tspan::Tspan], mut at: usize,
) -> Option<&crate::geometry::tspan::Tspan> {
    for t in pieces {
        let n = t.content.chars().count();
        if n == 0 && crate::geometry::tspan::is_paragraph_marker(t) { continue; }
        if at <= n { return Some(t); }
        at -= n;
    }
    None
}

/// `(all_caps, small_caps)` implied by an element's `text-transform` /
/// `font-variant`. The element side of the CASE group's sibling rule; also
/// what the panel display mirror reads. Mirrors the reference `case_flags`.
pub fn case_flags(text_transform: &str, font_variant: &str) -> (bool, bool) {
    (text_transform == "uppercase", font_variant == "small-caps")
}
/// `(superscript, subscript, numeric_pt)` implied by an element's
/// `baseline-shift`. The three are mutually exclusive on the element: a
/// `super` / `sub` keyword carries no number and a number carries neither
/// keyword. Mirrors the reference `baseline_shift_state`.
pub fn baseline_shift_state(bs: &str) -> (bool, bool, f64) {
    match bs.trim() {
        "super" => (true, false, 0.0),
        "sub" => (false, true, 0.0),
        other => (false, false, parse_pt(other).unwrap_or(0.0)),
    }
}
/// Overwrite `base`'s `group` attributes from the Character panel state,
/// leaving every other attribute of `base` untouched.
///
/// Only the COMMITTED field is read from `cp`. Everything else comes from
/// `base`:
///
/// - every attribute outside the group, trivially — that is field scoping;
/// - the SIBLING fields of the three multi-field groups (`Case`,
///   `Decoration`, `BaselineShift`), read back out of `base`'s own
///   attributes. Panel state is NOT a picture of the selection, so reading a
///   sibling from it destroyed the element's attribute: with
///   `text-decoration: line-through` on the element and the panel's
///   strikethrough flag at its `false` default, an Underline click wrote a
///   bare `underline`. Where the committed field conflicts with an
///   element-read sibling the COMMITTED field wins — it is what the user
///   just chose;
/// - and the values a derivation needs from the element — notably the
///   `Leading` group's Auto test, which compares the panel's leading against
///   the ELEMENT's `font_size * 1.2` rather than the panel's font size. The
///   whole-rebuild law used the panel's, which was harmless only because it
///   rewrote the size in the same breath; under the field-scoped law a
///   leading edit must not consult a font-size field the user did not touch.
///
/// Mirrors the reference `character_with_field`
/// (`workspace_interpreter/character_law.py`), whose `field` parameter is
/// this port's tagged `group`.
pub fn character_with_group(
    base: CharacterAttrs, cp: &CharacterPanelState, group: CharacterEditGroup,
) -> CharacterAttrs {
    use CharacterEditGroup as G;
    let mut c = base;
    match group {
        G::FontFamily => c.font_family = cp.font_family.clone(),
        G::Style => {
            // Unknown style names leave BOTH halves of the pair alone
            // rather than guessing one.
            if let Some((fw, fst)) = parse_style_name(&cp.style_name) {
                c.font_weight = fw;
                c.font_style = fst;
            }
        }
        G::FontSize => c.font_size = cp.font_size,
        G::Leading => {
            // Auto (an ABSENT line-height) is 120% of the ELEMENT's size.
            let auto = c.font_size * 1.2;
            c.line_height = if (cp.leading - auto).abs() < 1e-6 {
                String::new()
            } else {
                format!("{}pt", fmt_num(cp.leading))
            };
        }
        G::Kerning => c.kerning = kerning_attr(&cp.kerning),
        G::Tracking => {
            c.letter_spacing = if cp.tracking == 0.0 {
                String::new()
            } else {
                let em = fmt_num(cp.tracking / 1000.0);
                if em == "0" { String::new() } else { format!("{em}em") }
            };
        }
        G::VerticalScale => {
            c.vertical_scale = if cp.vertical_scale == 100.0 {
                String::new()
            } else {
                fmt_num(cp.vertical_scale)
            };
        }
        G::HorizontalScale => {
            c.horizontal_scale = if cp.horizontal_scale == 100.0 {
                String::new()
            } else {
                fmt_num(cp.horizontal_scale)
            };
        }
        G::BaselineShift(field) => {
            // THREE fields, one attribute: the two the user did not commit
            // come from the element, so a toggle turned OFF falls back to the
            // element's other keyword or its own numeric shift instead of
            // wiping the attribute with the panel's 0.
            let orig_bs = c.baseline_shift.clone();
            let foreign_bs = !is_known_baseline_shift(&orig_bs);
            let (mut sup, mut sub, mut num) = baseline_shift_state(&orig_bs);
            match field {
                BaselineField::Superscript => {
                    sup = cp.superscript;
                    if sup { sub = false; }
                }
                BaselineField::Subscript => {
                    sub = cp.subscript;
                    if sub { sup = false; }
                }
                BaselineField::Number => {
                    num = cp.baseline_shift;
                    // An explicit shift replaces super / sub; a committed 0
                    // does not, because 0 is what the input displays while
                    // super / sub is set.
                    if num != 0.0 { sup = false; sub = false; }
                }
            }
            c.baseline_shift = if sup {
                "super".to_string()
            } else if sub {
                "sub".to_string()
            } else if num != 0.0 {
                format!("{}pt", fmt_num(num))
            } else if foreign_bs {
                orig_bs
            } else {
                String::new()
            };
        }
        G::Rotation => {
            c.rotate = if cp.character_rotation == 0.0 {
                String::new()
            } else {
                fmt_num(cp.character_rotation)
            };
        }
        G::Case(field) => {
            // The sibling toggle comes from the element, so turning one off
            // cannot clear the other's attribute; the committed toggle turned
            // ON still wins the exclusion.
            let orig_tt = c.text_transform.clone();
            let orig_fv = c.font_variant.clone();
            let (mut all_caps, mut small_caps) = case_flags(&orig_tt, &orig_fv);
            match field {
                CaseField::AllCaps => all_caps = cp.all_caps,
                CaseField::SmallCaps => {
                    small_caps = cp.small_caps;
                    if small_caps { all_caps = false; }
                }
            }
            if all_caps {
                c.text_transform = "uppercase".into();
            } else if orig_tt == "uppercase" {
                c.text_transform = String::new();
            }
            if small_caps && !all_caps {
                c.font_variant = "small-caps".into();
            } else if orig_fv == "small-caps" {
                c.font_variant = String::new();
            }
        }
        G::Decoration(field) => {
            // One token list, two fields: the token the user did not commit
            // is read off the element, and foreign tokens (e.g. overline) stay in order.
            let orig_td = c.text_decoration.clone();
            let (mut underline, mut strikethrough) =
                text_decoration_flags(&orig_td);
            match field {
                DecorationField::Underline => underline = cp.underline,
                DecorationField::Strikethrough => strikethrough = cp.strikethrough,
            }
            c.text_decoration = text_decoration_with_flags(&orig_td, underline, strikethrough);
        }
        G::Language => c.xml_lang = cp.language.clone(),
        G::AaMode => {
            c.aa_mode = if cp.anti_aliasing == "Sharp" || cp.anti_aliasing.is_empty() {
                String::new()
            } else {
                cp.anti_aliasing.clone()
            };
        }
        G::NoBreak => c.no_break = cp.no_break,
    }
    c
}

// ── THE ENGINE'S DOOR ──────────────────────────────────────────────────────
// W2b-6's second half. The move above made the law reachable; this makes it
// CALLED. The shape is `stroke_host`'s, not `properties_host`'s: Properties'
// fields are DERIVED from the selection and its apply takes one value, while
// Character's are panel-local state whose SIBLING fields decide the write, so
// the apply needs the whole panel struct and the store is where the engine
// keeps it.

/// The Character panel's id: the store scope its keys live in.
pub const CHARACTER_PANEL: &str = "character_panel_content";

/// Every panel-local field of [`CharacterPanelState`], spelled as
/// `workspace/panels/character.yaml` declares it. A test partitions this
/// list against the YAML, so a field added to the panel and not to the struct
/// reds instead of silently reading its default forever.
pub const FIELDS: [&str; 26] = [
    "font_family", "style_name", "font_size", "leading", "kerning", "tracking",
    "vertical_scale", "horizontal_scale", "baseline_shift", "character_rotation",
    "all_caps", "small_caps", "superscript", "subscript", "underline",
    "strikethrough", "language", "anti_aliasing", "no_break",
    "snap_to_glyph_visible", "snap_baseline", "snap_x_height",
    "snap_glyph_bounds", "snap_proximity_guides", "snap_angular_guides",
    "snap_anchor_point",
];

/// True when a write to the Character panel's `key` reaches the selection.
/// The seven `snap_*` flags and the section-visibility flags are UI-only and
/// answer false: editing one must not push an undo step that changes nothing.
pub fn is_field_key(key: &str) -> bool {
    CharacterEditGroup::from_field(key).is_some()
}

/// Inverse of `parse_style_name`: build the Character-panel display name
/// from an element's font_weight / font_style. Falls back to `"Regular"`
/// for unrecognised combinations so the dropdown always shows a concrete
/// value.
pub fn format_style_name(font_weight: &str, font_style: &str) -> String {
    let bold = font_weight == "bold" || font_weight.parse::<u16>().map(|n| n >= 600).unwrap_or(false);
    let italic = font_style == "italic" || font_style == "oblique";
    match (bold, italic) {
        (true, true) => "Bold Italic".into(),
        (true, false) => "Bold".into(),
        (false, true) => "Italic".into(),
        (false, false) => "Regular".into(),
    }
}

/// **The Character panel's fields as the SELECTION holds them**: the first
/// selected Text / TextPath's attributes in the panel's units. Empty when no
/// text element is selected, and then the panel shows its stored values.
///
/// One law for the web's panel body (`dock_panel::build_live_panel_overrides`),
/// the web's menu (`panel_menu::live_panel_state`) and the engine's scope
/// (`panel_scope::engine_scope`). Swift's is `characterPanelLiveOverrides`.
/// While a text is being typed in the web asks [`shown_on_letters`] or
/// [`shown_at_caret`] instead (`AppState::shown_character_values`).
///
/// ⛔ The fields describe the selection, so a scope read from the STORE is
/// wrong for them, and visibly so for the two exclusive pairs (STATUS-flask
/// §944): a toggle writes one key and never clears its sibling, so after All
/// Caps then Small Caps the store still holds `all_caps: true` while the
/// element carries no transform. Since a toggle writes the NEGATION of what
/// it reads, that stale key also turns the next All Caps into a dead click.
/// It is W2b-7's law again (`paragraph_host::live_values`).
///
/// Several texts show what they share (ruled 2026-12-29); an element that is no
/// text is passed over.
pub fn live_values(doc: &crate::document::document::Document) -> ShownValues {
    doc.selection.iter()
        .filter_map(|es| doc.get_element(&es.path))
        .filter_map(character_attrs_of)
        .map(|a| shown_values(&a))
        .reduce(shared_values)
        .unwrap_or_default()
}

/// What two of them share: a field that differs is null, and a button is off.
fn shared_values(mut all: ShownValues, own: ShownValues) -> ShownValues {
    for (k, v) in all.iter_mut().filter(|(k, v)| own.get(*k) != Some(&**v)) {
        *v = if v.is_boolean() { false.into() } else { serde_json::Value::Null };
    }
    all
}

/// The panel's fields by name; a null is a blank field (the letters differ).
pub type ShownValues = serde_json::Map<String, serde_json::Value>;

/// What the panel shows of the letters `lo..hi`: a field what all of them
/// share, else null; a button on only if every letter has it. Pieces are
/// compared as SHOWN, so a weight of 700 and a `bold` agree.
pub fn shown_on_letters(
    base: &CharacterAttrs, pieces: &[crate::geometry::tspan::Tspan], lo: usize, hi: usize,
) -> ShownValues {
    let mut out: Option<ShownValues> = None;
    let mut end = 0;
    for t in pieces {
        let start = end;
        end += t.content.chars().count();
        if lo.max(start) >= hi.min(end) { continue; }
        let own = shown_values(&attrs_over(base, t));
        out = Some(match out {
            None => own,
            Some(all) => shared_values(all, own),
        });
    }
    out.unwrap_or_else(|| shown_values(base))
}

/// What the panel shows at a caret: what a letter typed there gets.
pub fn shown_at_caret(
    base: &CharacterAttrs, pieces: &[crate::geometry::tspan::Tspan], at: usize,
    waiting: Option<&crate::geometry::tspan::Tspan>,
) -> ShownValues {
    let lands = piece_a_letter_joins(pieces, at)
        .map_or_else(|| base.clone(), |t| attrs_over(base, t));
    shown_values(&waiting.map_or_else(|| lands.clone(), |w| attrs_over(&lands, w)))
}

/// What the panel shows of letters drawn with `a`, in the panel's units: every
/// field that owns an attribute. The reference's `shown_values`.
pub fn shown_values(a: &CharacterAttrs) -> ShownValues {
    use crate::geometry::tspan::{parse_em_as_thousandths, parse_pt};
    use serde_json::{json, Value as J};
    let mut m = ShownValues::new();
    let (u, s) = text_decoration_flags(&a.text_decoration);
    // Numeric baseline-shift: only read when super/sub isn't set.
    let bshift_pt = if a.baseline_shift == "super" || a.baseline_shift == "sub" {
        0.0
    } else {
        parse_pt(&a.baseline_shift).unwrap_or(0.0)
    };
    // Leading: empty = Auto (120% of font_size), else parsed pt.
    let leading_pt = if a.line_height.is_empty() {
        a.font_size * 1.2
    } else {
        parse_pt(&a.line_height).unwrap_or(a.font_size * 1.2)
    };
    // Tracking: parse "Nem" → N*1000 (panel stores 1/1000 em).
    let tracking_val = if a.letter_spacing.is_empty() {
        0.0
    } else {
        parse_em_as_thousandths(&a.letter_spacing).unwrap_or(0.0)
    };
    // Anti-aliasing: empty element field → panel default "Sharp".
    let aa_mode_display = if a.aa_mode.is_empty() { "Sharp".to_string() } else { a.aa_mode.clone() };
    // Kerning: named modes pass through to the panel combo_box verbatim;
    // numeric "{N}em" converts to a plain "{N*1000}" string (1/1000 em is the
    // panel's numeric unit). Empty element attribute shows as "Auto", the
    // spec default.
    let kerning_display = match a.kerning.as_str() {
        "" | "Auto" => "Auto".to_string(),
        "Optical" | "Metrics" => a.kerning.clone(),
        other => match parse_em_as_thousandths(other) {
            Some(n) => fmt_num(n),
            None => a.kerning.clone(),
        },
    };
    m.insert("font_family".into(), J::String(a.font_family.clone()));
    m.insert("font_size".into(), json!(a.font_size));
    m.insert("style_name".into(), J::String(format_style_name(&a.font_weight, &a.font_style)));
    m.insert("underline".into(), J::Bool(u));
    m.insert("strikethrough".into(), J::Bool(s));
    m.insert("all_caps".into(), J::Bool(a.text_transform == "uppercase"));
    m.insert("small_caps".into(), J::Bool(a.font_variant == "small-caps"));
    m.insert("superscript".into(), J::Bool(a.baseline_shift == "super"));
    m.insert("subscript".into(), J::Bool(a.baseline_shift == "sub"));
    m.insert("baseline_shift".into(), json!(bshift_pt));
    m.insert("leading".into(), json!(leading_pt));
    m.insert("tracking".into(), json!(tracking_val));
    m.insert("language".into(), J::String(a.xml_lang.clone()));
    m.insert("anti_aliasing".into(), J::String(aa_mode_display));
    // Character rotation: parse degrees; empty → 0.
    m.insert("character_rotation".into(), json!(a.rotate.parse::<f64>().unwrap_or(0.0)));
    // V/H scale: parse percent; empty → 100 (identity).
    m.insert("horizontal_scale".into(), json!(a.horizontal_scale.parse::<f64>().unwrap_or(100.0)));
    m.insert("vertical_scale".into(), json!(a.vertical_scale.parse::<f64>().unwrap_or(100.0)));
    m.insert("kerning".into(), J::String(kerning_display));
    m.insert("no_break".into(), J::Bool(a.no_break));
    m
}

/// The key of a tool's told state (`CanvasTool::sync_global_state`) that says what
/// a new text is written in.
pub const NEW_TEXT: &str = "new_text";

/// What a new text is written in: the font, style and size that the panel shows
/// (TYPING.md, *A new text*). Told to nobody they are the panel's first ones.
#[derive(Debug, Clone, PartialEq)]
pub struct NewTextLook {
    pub font_family: String,
    pub font_size: f64,
    pub font_weight: String,
    pub font_style: String,
}

impl Default for NewTextLook {
    fn default() -> Self { Self::told(&serde_json::Value::Null) }
}

impl NewTextLook {
    /// The panel's fields as a tool is told them: what it shows of a selected text,
    /// and its own where that is blank or none is selected.
    pub fn fields(own: &CharacterPanelState, shown: &ShownValues) -> serde_json::Value {
        let (mut cp, mut out) = (own.clone(), serde_json::Map::new());
        for key in ["font_family", "style_name", "font_size"] {
            if let Some(v) = shown.get(key) { cp.set_field(key, v); }
        }
        out.insert("font_family".into(), cp.font_family.into());
        out.insert("style_name".into(), cp.style_name.into());
        out.insert("font_size".into(), cp.font_size.into());
        out.into()
    }

    pub fn told(fields: &serde_json::Value) -> Self {
        let mut cp = CharacterPanelState::default();
        for (key, v) in fields.as_object().into_iter().flatten() { cp.set_field(key, v); }
        let (font_weight, font_style) = parse_style_name(&cp.style_name)
            .unwrap_or_else(|| ("normal".into(), "normal".into()));
        Self { font_family: cp.font_family, font_size: cp.font_size, font_weight, font_style }
    }
}

impl CharacterPanelState {
    /// Write ONE field from a YAML-interpreted value. A value of the wrong
    /// type, and an unknown key, write nothing — the panel keeps its default
    /// rather than taking a zero from a malformed store entry.
    pub fn set_field(&mut self, key: &str, v: &serde_json::Value) {
        let num = |v: &serde_json::Value| v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()));
        match key {
            "font_family" => if let Some(x) = v.as_str() { self.font_family = x.into() },
            "style_name" => if let Some(x) = v.as_str() { self.style_name = x.into() },
            // A script can write a number too, and the
            // reference stringifies the field before reading it
            // (`character_law.py`, `kerning_attr(str(...))`), so 50 and "50"
            // are one entry. Taking only a string dropped every number.
            "kerning" => if let Some(x) = v.as_str() {
                self.kerning = x.into()
            } else if let Some(n) = v.as_f64() {
                self.kerning = format!("{n}")
            },
            "language" => if let Some(x) = v.as_str() { self.language = x.into() },
            "anti_aliasing" => if let Some(x) = v.as_str() { self.anti_aliasing = x.into() },
            "font_size" => if let Some(x) = num(v) { self.font_size = x },
            "leading" => if let Some(x) = num(v) { self.leading = x },
            "tracking" => if let Some(x) = num(v) { self.tracking = x },
            "vertical_scale" => if let Some(x) = num(v) { self.vertical_scale = x },
            "horizontal_scale" => if let Some(x) = num(v) { self.horizontal_scale = x },
            "baseline_shift" => if let Some(x) = num(v) { self.baseline_shift = x },
            "character_rotation" => if let Some(x) = num(v) { self.character_rotation = x },
            "all_caps" => if let Some(x) = v.as_bool() { self.all_caps = x },
            "small_caps" => if let Some(x) = v.as_bool() { self.small_caps = x },
            "superscript" => if let Some(x) = v.as_bool() { self.superscript = x },
            "subscript" => if let Some(x) = v.as_bool() { self.subscript = x },
            "underline" => if let Some(x) = v.as_bool() { self.underline = x },
            "strikethrough" => if let Some(x) = v.as_bool() { self.strikethrough = x },
            "no_break" => if let Some(x) = v.as_bool() { self.no_break = x },
            "snap_to_glyph_visible" => if let Some(x) = v.as_bool() { self.snap_to_glyph_visible = x },
            "snap_baseline" => if let Some(x) = v.as_bool() { self.snap_baseline = x },
            "snap_x_height" => if let Some(x) = v.as_bool() { self.snap_x_height = x },
            "snap_glyph_bounds" => if let Some(x) = v.as_bool() { self.snap_glyph_bounds = x },
            "snap_proximity_guides" => if let Some(x) = v.as_bool() { self.snap_proximity_guides = x },
            "snap_angular_guides" => if let Some(x) = v.as_bool() { self.snap_angular_guides = x },
            "snap_anchor_point" => if let Some(x) = v.as_bool() { self.snap_anchor_point = x },
            _ => {}
        }
    }

    /// The panel as the store holds it. ⚠️ **Unlike Stroke there is NO flat
    /// global spelling to fall back to** — every Character control binds
    /// `panel.<field>` only (`workspace/panels/character.yaml`), which
    /// `CharacterEditGroup::from_field`'s own doc comment records. A null or
    /// absent entry leaves the declared default.
    pub fn from_store(store: &crate::interpreter::state_store::StateStore) -> Self {
        let mut cp = Self::default();
        for f in FIELDS {
            let v = store.get_panel(CHARACTER_PANEL, f);
            if !v.is_null() {
                cp.set_field(f, v);
            }
        }
        cp
    }
}

/// **Push a Character-panel edit onto every Text / TextPath in the selection,
/// field-scoped.** Returns whether the document changed.
///
/// This is the WHOLE-ELEMENT route and it is the only one the engine has. The
/// web app's two other routes (the next-typed-character override and the
/// per-range tspan write) read the active tool's EDIT SESSION, which is UI
/// state with no engine counterpart; they stay in `AppState`. Nothing here
/// touches panel display state — `character_panel_post_write`'s Auto-leading
/// bump is web-side by the same rule, so **the engine path does not get it,
/// and that is correct: there is no panel here to display it.**
///
/// One `edit_document` for the whole selection, so a multi-element font change
/// is ONE undo step (OP_LOG.md Increment 1).
pub fn apply_to_selection(
    model: &mut crate::document::model::Model, cp: &CharacterPanelState, edited: &str,
) -> bool {
    // A field owning no element attribute must not reach the document.
    let Some(group) = CharacterEditGroup::from_field(edited) else { return false };
    // PER ELEMENT: the group's attributes come from panel state and every
    // other attribute is lifted from THIS element, so a multi-element
    // selection keeps each element's own values.
    write_on_selected_texts(model, |attrs, pieces| {
        if group == CharacterEditGroup::NoBreak {
            // Only the pieces hold it.
            for t in pieces.iter_mut().filter(|t| !t.content.is_empty()) {
                t.jas_no_break = cp.no_break.then_some(true);
            }
            *pieces = crate::geometry::tspan::merge(pieces);
        } else {
            *attrs = character_with_group(attrs.clone(), cp, group);
        }
    })
}

/// The panel's Reset Panel on the selection: every selected text plain, its
/// pieces without what the panel can write on them, and equal pieces joined.
/// Returns whether a text was there.
pub fn reset_selection(model: &mut crate::document::model::Model) -> bool {
    write_on_selected_texts(model, |attrs, pieces| {
        // `none`, as a file says it, is no line either: it stays.
        let no_line = attrs.text_decoration == "none";
        *attrs = plain_attrs();
        if no_line { attrs.text_decoration = "none".into(); }
        for t in pieces.iter_mut() {
            t.font_family = None;
            t.font_size = None;
            t.font_weight = None;
            t.font_style = None;
            t.text_decoration = None;
            t.text_transform = None;
            t.font_variant = None;
            t.baseline_shift = None;
            t.line_height = None;
            t.letter_spacing = None;
            t.rotate = None;
            t.xml_lang = None;
            t.jas_aa_mode = None;
            t.jas_no_break = None;
            t.jas_script = None;
            t.jas_kerning_mode = None;
            t.horizontal_scale = None;
            t.vertical_scale = None;
        }
        *pieces = crate::geometry::tspan::merge(pieces);
    })
}

/// `write` on the character attributes and the pieces of every selected Text /
/// TextPath, in one edit. Returns whether there was one.
fn write_on_selected_texts(
    model: &mut crate::document::model::Model,
    write: impl Fn(&mut CharacterAttrs, &mut Vec<crate::geometry::tspan::Tspan>),
) -> bool {
    use crate::geometry::element::Element;
    let mut doc = model.document().clone();
    let mut changed = false;
    for es in doc.selection.clone() {
        let new_elem = match doc.get_element(&es.path) {
            Some(Element::Text(t)) => {
                let (mut attrs, mut nt) = (character_attrs_for!(t), t.clone());
                write(&mut attrs, &mut nt.tspans);
                set_character_attrs!(nt, attrs);
                Element::Text(nt)
            }
            Some(Element::TextPath(tp)) => {
                let (mut attrs, mut ntp) = (character_attrs_for!(tp), tp.clone());
                write(&mut attrs, &mut ntp.tspans);
                set_character_attrs!(ntp, attrs);
                Element::TextPath(ntp)
            }
            _ => continue,
        };
        doc = doc.replace_element(&es.path, new_elem);
        changed = true;
    }
    if changed {
        model.edit_document(doc);
    }
    changed
}

/// The engine's entry point: apply the value the store now holds for `key`.
pub fn apply_field(
    model: &mut crate::document::model::Model,
    store: &crate::interpreter::state_store::StateStore,
    key: &str,
) -> bool {
    apply_to_selection(model, &CharacterPanelState::from_store(store), key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⛔ **EVERY ARM IN THIS MODULE RUNS IN A BUILD WITH NO WEB FEATURE, AND
    /// THAT IS THE WHOLE POINT OF W2b-6.** Before this move the character law
    /// lived inside `#[cfg(feature = "web")] app_state`, so not one of these
    /// tests could be written: the types they name did not exist in a web-free
    /// build. They are the reachability receipt, not extra coverage — the
    /// behaviour they assert was already asserted web-side and still is.
    ///
    /// ⚠️ **THE COMMAND MATTERS, AND THE OBVIOUS ONE IS WRONG.** This crate
    /// declares `default = ["web"]`, so `cargo test --lib` — and even
    /// `cargo test --lib --features ffi` — BUILD WITH THE WEB FEATURE ON. The
    /// web-free set is the one CI runs at `test.yml:1488`:
    ///
    /// ```text
    /// cargo test --lib --no-default-features --features ffi
    /// ```
    ///
    /// The first draft of this comment claimed these arms prove reachability
    /// because they pass under `cargo test --lib`. They do pass there, and it
    /// proved nothing: that build has `web` on, so the arms would have passed
    /// just as well with the module still gated. Same family as the brief's
    /// `cargo test --lib` / ffi trap — **the feature set you think you are
    /// testing is not the one cargo built.**
    ///
    /// Driven, so the arms are load-bearing rather than decorative: re-gate the
    /// module in `interpreter/mod.rs` and run the web-free command above — the
    /// count falls 2715 → 2711 and all four arms disappear from the run.
    fn panel() -> CharacterPanelState {
        CharacterPanelState::default()
    }

    fn attrs() -> CharacterAttrs {
        CharacterAttrs {
            font_family: "Georgia".into(),
            font_size: 30.0,
            font_weight: "bold".into(),
            font_style: "italic".into(),
            text_decoration: "underline".into(),
            text_transform: "uppercase".into(),
            font_variant: "small-caps".into(),
            baseline_shift: "super".into(),
            line_height: "36pt".into(),
            letter_spacing: "0.05em".into(),
            xml_lang: "fr".into(),
            aa_mode: "crisp".into(),
            rotate: "15".into(),
            horizontal_scale: "110".into(),
            vertical_scale: "120".into(),
            kerning: "Optical".into(),
            no_break: false,
        }
    }

    /// Every `panel.<key>` the Character panel's YAML declares. Read from the
    /// artifact, because a key list typed into a test is a claim about the
    /// panel that nothing re-checks when the panel changes — the seat's own
    /// "no typed expectations, derive them from the artifact's bytes" rule.
    fn declared_panel_keys() -> Vec<String> {
        let src = std::fs::read_to_string(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../workspace/panels/character.yaml"))
            .expect("character.yaml is readable");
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
        assert!(out.len() > 20, "read only {} keys — the YAML's shape changed", out.len());
        out
    }

    /// **THE FIELD → GROUP TABLE, PARTITIONED AGAINST THE PANEL'S OWN YAML,
    /// AND EVERY NUMBER IS DERIVED.** The panel declares N keys; each either
    /// owns an element attribute or is UI-only, and the split must be exactly
    /// the nineteen against the seven `snap_*` flags. Drift in EITHER
    /// direction reds: a key added to the YAML with no mapping lands in
    /// `no_group` and is not one of the seven, and a mapping dropped from the
    /// table takes the count below nineteen. Both drove.
    #[test]
    fn the_yaml_keys_partition_into_the_nineteen_that_write_and_the_seven_flags() {
        let declared = declared_panel_keys();
        let (owns, no_group): (Vec<&String>, Vec<&String>) = declared.iter()
            .partition(|k| CharacterEditGroup::from_field(k).is_some());
        assert_eq!(owns.len(), 19,
                   "nineteen keys own an attribute; the YAML now maps {}: {:?}", owns.len(), owns);
        let mut flags: Vec<&str> = no_group.iter().map(|s| s.as_str()).collect();
        flags.sort_unstable();
        assert_eq!(flags, ["snap_anchor_point", "snap_angular_guides", "snap_baseline",
                           "snap_glyph_bounds", "snap_proximity_guides",
                           "snap_to_glyph_visible", "snap_x_height"],
                   "a declared key owns no group and is not one of the seven UI-only flags");
        // Anti-vacuity: the partition covers the whole declared set, so neither
        // side can be right by being empty.
        assert_eq!(owns.len() + flags.len(), declared.len());
    }

    /// A key that owns no element attribute must map to no group, or a UI-only
    /// toggle pushes an undo step that changes nothing.
    #[test]
    fn ui_only_keys_own_no_group() {
        for k in ["snap_baseline", "snap_x_height", "snap_glyph_bounds",
                  "snap_to_glyph_visible", "snap_proximity_guides",
                  "snap_angular_guides", "snap_anchor_point", "not_a_field"] {
            assert!(CharacterEditGroup::from_field(k).is_none(), "{k}");
        }
    }

    /// **THE LAW ITSELF, ENGINE-SIDE: a field edit writes its OWN group and
    /// leaves the other attributes exactly as the element had them.**
    /// This is the clobber that `transcripts/CHARACTER.md` records — a Tracking
    /// edit on a 30pt bold italic underlined Georgia run resetting it to the
    /// panel's defaults — and until this move no build without `--features web`
    /// could even ask the question.
    #[test]
    fn an_edit_writes_only_its_own_group() {
        let base = attrs();
        let mut cp = panel();
        cp.font_size = 48.0;
        let out = character_with_group(base.clone(), &cp,
                                       CharacterEditGroup::from_field("font_size").unwrap());
        assert_eq!(out.font_size, 48.0, "the edited group did not land");
        // Anti-vacuity: the fixture differs from the panel's defaults on every
        // attribute below, so "unchanged" is a reading and not a tautology.
        assert_ne!(base.font_family, cp.font_family);
        assert_eq!(out.font_family, base.font_family);
        assert_eq!(out.font_weight, base.font_weight);
        assert_eq!(out.font_style, base.font_style);
        assert_eq!(out.text_decoration, base.text_decoration);
        assert_eq!(out.text_transform, base.text_transform);
        assert_eq!(out.font_variant, base.font_variant);
        assert_eq!(out.baseline_shift, base.baseline_shift);
        assert_eq!(out.letter_spacing, base.letter_spacing);
        assert_eq!(out.xml_lang, base.xml_lang);
        assert_eq!(out.aa_mode, base.aa_mode);
        assert_eq!(out.rotate, base.rotate);
        assert_eq!(out.horizontal_scale, base.horizontal_scale);
        assert_eq!(out.vertical_scale, base.vertical_scale);
        assert_eq!(out.kerning, base.kerning);
    }

    /// The sixteen element attributes, as `(name, value)`, so a change set can
    /// be computed without naming which group owns what — naming that here
    /// would re-implement `character_with_group` and the arm would agree with
    /// it by construction.
    fn as_pairs(a: &CharacterAttrs) -> Vec<(&'static str, String)> {
        vec![
            ("font_family", a.font_family.clone()),
            ("font_size", a.font_size.to_string()),
            ("font_weight", a.font_weight.clone()),
            ("font_style", a.font_style.clone()),
            ("text_decoration", a.text_decoration.clone()),
            ("text_transform", a.text_transform.clone()),
            ("font_variant", a.font_variant.clone()),
            ("baseline_shift", a.baseline_shift.clone()),
            ("line_height", a.line_height.clone()),
            ("letter_spacing", a.letter_spacing.clone()),
            ("xml_lang", a.xml_lang.clone()),
            ("aa_mode", a.aa_mode.clone()),
            ("rotate", a.rotate.clone()),
            ("horizontal_scale", a.horizontal_scale.clone()),
            ("vertical_scale", a.vertical_scale.clone()),
            ("kerning", a.kerning.clone()),
            ("no_break", a.no_break.to_string()),
        ]
    }

    /// A panel whose every field differs from `attrs()`, so "this attribute did
    /// not change" is a reading and never an accident of two values matching.
    fn contrary_panel() -> CharacterPanelState {
        let mut cp = CharacterPanelState::default();
        cp.font_family = "Helvetica".into();
        cp.style_name = "Bold".into();
        cp.font_size = 48.0;
        cp.leading = 99.0;
        cp.kerning = "Metrics".into();
        cp.tracking = 250.0;
        cp.vertical_scale = 80.0;
        cp.horizontal_scale = 90.0;
        cp.baseline_shift = 7.0;
        cp.character_rotation = 45.0;
        cp.all_caps = false;
        cp.small_caps = false;
        cp.superscript = false;
        cp.subscript = true;
        cp.underline = false;
        cp.strikethrough = true;
        cp.language = "de".into();
        cp.anti_aliasing = "sharp".into();
        cp.no_break = true;
        cp
    }

    /// **THE CLOBBER GUARD, OVER ALL NINETEEN FIELDS — the declared gap in
    /// W2b-6's price ("the 24 inputs' individual arms") for the apply side.**
    ///
    /// `transcripts/CHARACTER.md` records the defect this law exists to stop:
    /// a Tracking edit on a 30pt bold italic underlined Georgia run reset it to
    /// the panel's defaults — *sixteen attributes clobbered by one edit*. So
    /// for every key the panel declares: the edit must change at least one
    /// attribute (or the field is dead) and at most two (the largest groups —
    /// Style, Case — own exactly a pair), against a panel that differs from the
    /// element on every field.
    ///
    /// It deliberately does NOT assert WHICH attributes each group owns: that
    /// table is what `character_with_group` implements, and an arm that
    /// restated it would agree with the implementation by construction and
    /// survive any mutation of it.
    #[test]
    fn no_single_field_edit_clobbers_more_than_its_own_group() {
        let base = attrs();
        let cp = contrary_panel();
        let mut covered: std::collections::BTreeSet<&'static str> = Default::default();
        let mut sizes = Vec::new();
        for key in declared_panel_keys() {
            let Some(group) = CharacterEditGroup::from_field(&key) else { continue };
            let out = character_with_group(base.clone(), &cp, group);
            let before = as_pairs(&base);
            let after = as_pairs(&out);
            let changed: Vec<&'static str> = before.iter().zip(after.iter())
                .filter(|(b, a)| b.1 != a.1)
                .map(|(b, _)| b.0)
                .collect();
            assert!(!changed.is_empty(),
                    "`{key}` changed nothing: the field is dead, or the contrary \
                     panel happens to match the element on it");
            assert!(changed.len() <= 2,
                    "`{key}` wrote {} attributes {:?} — an edit must not reach \
                     outside its own group (CHARACTER.md, the field-scoped apply law)",
                    changed.len(), changed);
            sizes.push((key.clone(), changed.len()));
            covered.extend(changed);
        }
        assert_eq!(sizes.len(), 19, "not every mapped key was driven");
        // Anti-vacuity on the SWEEP, not just on each arm: if the groups
        // between them touched only one or two attributes, every assert above
        // would pass and the law would be untested over most of the element.
        assert!(covered.len() >= 12,
                "the nineteen edits touched only {} of the seventeen attributes \
                 {:?} — this arm is not exercising the law", covered.len(), covered);
    }
}
