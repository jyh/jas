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
/// eleven groups have one field each, so there is nothing to tag.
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
            // The seven snap_* flags and the section-visibility flags are
            // UI-only state: toggling one must not push an undo step that
            // changes nothing.
            _ => return None,
        })
    }

    /// Whether this group has ANY tspan-level representation.
    ///
    /// `Tspan` carries no glyph scales and no kerning mode, so a per-range
    /// write of those three groups can express nothing at all. The apply
    /// returns before touching the document rather than pushing an undo step
    /// that changes nothing — the same clause the `snap_*` flags get. (A
    /// tspan-level kerning / scale is banked in CHARACTER.md's follow-ups.)
    pub fn writes_tspan_field(self) -> bool {
        use CharacterEditGroup as G;
        !matches!(self, G::Kerning | G::VerticalScale | G::HorizontalScale)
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
        }
    };
}
// `macro_rules!` is textual, not path-resolved: without this the macro is
// invisible to `use crate::interpreter::character_host::character_attrs_for`.
pub(crate) use character_attrs_for;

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
// `macro_rules!` is textual, not path-resolved: without this the macro is
// invisible to `use crate::interpreter::character_host::set_character_attrs`.
pub(crate) use set_character_attrs;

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
    if let Some(v) = t.baseline_shift { a.baseline_shift = unit(v, "pt"); }
    if let Some(v) = t.line_height { a.line_height = format!("{}pt", fmt_num(v)); }
    if let Some(v) = t.letter_spacing { a.letter_spacing = unit(v, "em"); }
    if let Some(v) = t.rotate { a.rotate = unit(v, ""); }
    if let Some(v) = &t.xml_lang { a.xml_lang = v.clone(); }
    if let Some(v) = &t.jas_aa_mode { a.aa_mode = v.clone(); }
    a
}

/// Write on `t` what a press of `group` gives a piece drawn with `drawn`.
/// Nothing of another group is touched, and a setting equal to the text's is
/// written too: `identity_omit_tspan` takes it out where the text is known.
///
/// Super / sub writes nothing, for a piece holds its shift as a number
/// (CHARACTER.md, Super / sub on a part of a text); nor does a shift the panel can not read.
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
            "" => t.baseline_shift = Some(0.0),
            word => if let Some(n) = parse_pt(word) { t.baseline_shift = Some(n) },
        },
        G::Rotation => t.rotate = Some(a.rotate.parse().unwrap_or(0.0)),
        G::Case(_) => { t.text_transform = Some(a.text_transform); t.font_variant = Some(a.font_variant); }
        G::Decoration(_) => t.text_decoration =
            Some(a.text_decoration.split_whitespace().map(String::from).collect()),
        G::Language => t.xml_lang = Some(a.xml_lang),
        G::AaMode => t.jas_aa_mode = Some(a.aa_mode),
        G::Kerning | G::VerticalScale | G::HorizontalScale => {}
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
pub const FIELDS: [&str; 25] = [
    "font_family", "style_name", "font_size", "leading", "kerning", "tracking",
    "vertical_scale", "horizontal_scale", "baseline_shift", "character_rotation",
    "all_caps", "small_caps", "superscript", "subscript", "underline",
    "strikethrough", "language", "anti_aliasing",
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

/// **The Character panel's fields as the SELECTION holds them**: across every
/// selected Text / TextPath, what all of their letters share (via
/// [`shown_on_letters`], row 912), blank (`null`) or off (`false`) where they
/// differ. Empty when no text element is selected, and then the panel shows
/// its stored values.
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
pub fn live_values(doc: &crate::document::document::Document) -> ShownValues {
    let mut out: Option<ShownValues> = None;
    for es in &doc.selection {
        let Some(own) = doc.get_element(&es.path).and_then(shown_on_element) else {
            continue;
        };
        match &mut out {
            None => out = Some(own),
            Some(all) => merge_shown(all, &own),
        }
    }
    out.unwrap_or_default()
}

/// The panel's fields by name; a null is a blank field (the letters differ).
pub type ShownValues = serde_json::Map<String, serde_json::Value>;

/// Intersect two shown-value maps: shared fields stand, differing value fields
/// become `null` (blank), and differing booleans become `false`.
fn merge_shown(all: &mut ShownValues, own: &ShownValues) {
    use serde_json::Value as J;
    for (k, v) in all.iter_mut() {
        if let Some(other) = own.get(k) && v != other {
            *v = if v.is_boolean() || other.is_boolean() {
                J::Bool(false)
            } else {
                J::Null
            };
        }
    }
}

/// What the panel shows of one text element selected as an object (row 912):
/// as if every letter in it were selected; a text with no letters shows its
/// own settings.
fn shown_on_element(elem: &crate::geometry::element::Element) -> Option<ShownValues> {
    use crate::geometry::element::{Element, TextElem, TextPathElem};
    let base = character_attrs_of(elem)?;
    let pieces = match elem {
        Element::Text(TextElem { tspans, .. }) | Element::TextPath(TextPathElem { tspans, .. }) => {
            tspans.as_slice()
        }
        _ => return Some(shown_values(&base)),
    };
    let total: usize = pieces.iter().map(|t| t.content.chars().count()).sum();
    Some(shown_on_letters(&base, pieces, 0, total))
}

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
        match &mut out {
            None => out = Some(own),
            Some(all) => merge_shown(all, &own),
        }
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
    m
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
            // The Kerning control is a number_input and commits a NUMBER; the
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

/// Apply one Character-panel group to the tspans of a Text / TextPath selected
/// as an object (row 912). Each non-marker piece takes the press over what it
/// is drawn with (`attrs_over` of the OLD element) and keeps a group setting
/// only where it differs from `now`. Returns `Some(merged)` only when at least
/// one piece changed.
fn apply_group_to_pieces(
    base: &CharacterAttrs,
    now: &CharacterAttrs,
    new_elem: &crate::geometry::element::Element,
    pieces: &[crate::geometry::tspan::Tspan],
    cp: &CharacterPanelState,
    group: CharacterEditGroup,
) -> Option<Vec<crate::geometry::tspan::Tspan>> {
    use crate::geometry::tspan::{identity_omit_tspan, is_paragraph_marker, merge};
    use CharacterEditGroup as G;
    if !group.writes_tspan_field() || pieces.is_empty() {
        return None;
    }
    let mut out = pieces.to_vec();
    let mut any_piece = false;
    for t in &mut out {
        if t.content.is_empty() && is_paragraph_marker(t) {
            continue;
        }
        let orig = t.clone();
        let drawn = attrs_over(base, t);
        let want = character_with_group(drawn.clone(), cp, group);
        press_on_piece(t, drawn, cp, group);
        identity_omit_tspan(t, new_elem);
        match group {
            G::FontFamily => {
                if want.font_family == now.font_family { t.font_family = None; }
            }
            G::Style => {
                if want.font_weight == now.font_weight { t.font_weight = None; }
                if want.font_style == now.font_style { t.font_style = None; }
            }
            G::FontSize => {
                if (want.font_size - now.font_size).abs() < 1e-6 { t.font_size = None; }
            }
            G::Leading => {
                if want.line_height == now.line_height { t.line_height = None; }
            }
            G::Tracking => {
                if want.letter_spacing == now.letter_spacing { t.letter_spacing = None; }
            }
            G::BaselineShift(_) => {
                if want.baseline_shift == now.baseline_shift { t.baseline_shift = None; }
            }
            G::Rotation => {
                if want.rotate == now.rotate { t.rotate = None; }
            }
            G::Case(_) => {
                if want.text_transform == now.text_transform { t.text_transform = None; }
                if want.font_variant == now.font_variant { t.font_variant = None; }
            }
            G::Decoration(_) => {
                if want.text_decoration == now.text_decoration { t.text_decoration = None; }
            }
            G::Language => {
                if want.xml_lang == now.xml_lang { t.xml_lang = None; }
            }
            G::AaMode => {
                if want.aa_mode == now.aa_mode { t.jas_aa_mode = None; }
            }
            G::Kerning | G::VerticalScale | G::HorizontalScale => {}
        }
        if *t != orig {
            any_piece = true;
        }
    }
    if !any_piece {
        return None;
    }
    let merged = merge(&out);
    (merged != pieces).then_some(merged)
}

/// Apply one Character-panel group to a single Text / TextPath selected as an
/// object (row 912; CHARACTER.md, Selection model rule 4). The element takes
/// the press as before; each piece takes it over what it is drawn with and
/// keeps a setting of the group only where it differs from the element's new
/// setting. Returns `None` when nothing changed so callers push no undo step.
pub fn apply_group_to_element(
    elem: &crate::geometry::element::Element,
    cp: &CharacterPanelState,
    group: CharacterEditGroup,
) -> Option<crate::geometry::element::Element> {
    use crate::geometry::element::Element;
    let base = character_attrs_of(elem)?;
    let now = character_with_group(base.clone(), cp, group);
    let attrs_changed = now != base;
    match elem {
        Element::Text(t) => {
            let mut nt = t.clone();
            set_character_attrs!(nt, now);
            let probe = Element::Text(nt.clone());
            let new_tspans = apply_group_to_pieces(&base, &now, &probe, &t.tspans, cp, group);
            let pieces_changed = new_tspans.is_some();
            if let Some(ts) = new_tspans {
                nt.tspans = ts;
            }
            (attrs_changed || pieces_changed).then(|| Element::Text(nt))
        }
        Element::TextPath(tp) => {
            let mut ntp = tp.clone();
            set_character_attrs!(ntp, now);
            let probe = Element::TextPath(ntp.clone());
            let new_tspans = apply_group_to_pieces(&base, &now, &probe, &tp.tspans, cp, group);
            let pieces_changed = new_tspans.is_some();
            if let Some(ts) = new_tspans {
                ntp.tspans = ts;
            }
            (attrs_changed || pieces_changed).then(|| Element::TextPath(ntp))
        }
        _ => None,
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
/// is ONE undo step (OP_LOG.md Increment 1), and a press that changes nothing
/// pushes NO undo step (row 912).
pub fn apply_to_selection(
    model: &mut crate::document::model::Model, cp: &CharacterPanelState, edited: &str,
) -> bool {
    use crate::geometry::element::Element;
    // A field owning no element attribute must not reach the document.
    let Some(group) = CharacterEditGroup::from_field(edited) else { return false };
    let mut doc = model.document().clone();
    let paths: Vec<Vec<usize>> = doc.selection.iter()
        .filter(|es| matches!(doc.get_element(&es.path),
                              Some(Element::Text(_)) | Some(Element::TextPath(_))))
        .map(|es| es.path.clone())
        .collect();
    let mut changed = false;
    for path in paths {
        // PER ELEMENT: the group's attributes come from panel state and every
        // other attribute is lifted from THIS element, so a multi-element
        // selection keeps each element's own values.
        if let Some(e) = doc.get_element(&path)
            .and_then(|el| apply_group_to_element(el, cp, group))
        {
            doc = doc.replace_element(&path, e);
            changed = true;
        }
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
    /// the censused eighteen against the seven `snap_*` flags. Drift in EITHER
    /// direction reds: a key added to the YAML with no mapping lands in
    /// `no_group` and is not one of the seven, and a mapping dropped from the
    /// table takes the count below eighteen. Both drove.
    #[test]
    fn the_yaml_keys_partition_into_the_censused_eighteen_and_the_seven_flags() {
        let declared = declared_panel_keys();
        let (owns, no_group): (Vec<&String>, Vec<&String>) = declared.iter()
            .partition(|k| CharacterEditGroup::from_field(k).is_some());
        assert_eq!(owns.len(), 18,
                   "the censused table is 18 (reference 18 · Rust 18 · Swift 18); \
                    the YAML now maps {}: {:?}", owns.len(), owns);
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
    /// leaves the other fifteen attributes exactly as the element had them.**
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
        cp
    }

    /// **THE CLOBBER GUARD, OVER ALL EIGHTEEN GROUPS — the declared gap in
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
        assert_eq!(sizes.len(), 18, "not every mapped key was driven");
        // Anti-vacuity on the SWEEP, not just on each arm: if the groups
        // between them touched only one or two attributes, every assert above
        // would pass and the law would be untested over most of the element.
        assert!(covered.len() >= 12,
                "the eighteen edits touched only {} of the sixteen attributes \
                 {:?} — this arm is not exercising the law", covered.len(), covered);
    }

    /// The three groups with no tspan-level representation must say so, or a
    /// per-range write pushes an undo step that can express nothing.
    #[test]
    fn exactly_three_groups_cannot_be_written_on_a_range() {
        let cannot: Vec<&str> = ["font_family", "style_name", "font_size", "leading",
                                 "kerning", "tracking", "vertical_scale",
                                 "horizontal_scale", "baseline_shift", "superscript",
                                 "subscript", "character_rotation", "all_caps",
                                 "small_caps", "underline", "strikethrough",
                                 "language", "anti_aliasing"]
            .into_iter()
            .filter(|k| !CharacterEditGroup::from_field(k).unwrap().writes_tspan_field())
            .collect();
        assert_eq!(cannot, vec!["kerning", "vertical_scale", "horizontal_scale"]);
    }

    /// Row 912: a text (or text on a path, or several texts selected at once)
    /// selected as an object shows what all its pieces share, blank or off
    /// where they differ, while a text with no pieces shows its own settings.
    #[test]
    fn live_values_reads_pieces_multi_selection_and_text_path() {
        use std::rc::Rc;
        use crate::document::document::{Document, ElementSelection};
        use crate::geometry::element::{
            CommonProps, Element, LayerElem, PathCommand, RectElem, TextElem, TextPathElem,
        };
        use crate::geometry::tspan::Tspan;

        let span = |content: &str, weight: Option<&str>, size: Option<f64>, deco: Option<&[&str]>| Tspan {
            content: content.into(),
            font_weight: weight.map(String::from),
            font_size: size,
            text_decoration: deco.map(|d| d.iter().map(|s| (*s).to_string()).collect()),
            ..Tspan::default_tspan()
        };

        // 0: plain text with one bold word
        let mut t_mixed = TextElem::from_string(
            0.0, 0.0, "", "Helvetica", 30.0, "normal", "normal", "", 0.0, 0.0,
            None, None, CommonProps::default(),
        );
        t_mixed.tspans = vec![span("Hello ", None, None, None), span("World", Some("bold"), None, None)];

        // 1: text with no pieces (must keep its own settings)
        let mut t_empty = TextElem::from_string(
            0.0, 40.0, "", "Georgia", 24.0, "bold", "normal", "underline", 0.0, 0.0,
            None, None, CommonProps::default(),
        );
        t_empty.tspans = Vec::new();

        // 2: text on a path with one bold word
        let mut tp_mixed = TextPathElem::from_string(
            vec![PathCommand::MoveTo { x: 0.0, y: 80.0 }, PathCommand::LineTo { x: 200.0, y: 80.0 }],
            "", 0.0, "Helvetica", 30.0, "normal", "normal", "", None, None, CommonProps::default(),
        );
        tp_mixed.tspans = vec![span("ab", Some("bold"), None, None), span("cd", None, None, None)];

        // 3: text on a path whose pieces all share Bold (mixed spellings)
        let mut tp_bold = TextPathElem::from_string(
            vec![PathCommand::MoveTo { x: 0.0, y: 120.0 }, PathCommand::LineTo { x: 200.0, y: 120.0 }],
            "", 0.0, "Helvetica", 30.0, "normal", "normal", "", None, None, CommonProps::default(),
        );
        tp_bold.tspans = vec![span("ab", Some("bold"), None, None), span("cd", Some("700"), None, None)];

        // 4: non-text rect
        let r = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });

        // 5: all-underlined text via span (size 20)
        let mut t_under = TextElem::from_string(
            0.0, 160.0, "", "Helvetica", 20.0, "bold", "normal", "", 0.0, 0.0,
            None, None, CommonProps::default(),
        );
        t_under.tspans = vec![span("u", None, None, Some(&["underline"]))];

        let doc_sel = |indices: &[usize]| Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![
                    Rc::new(Element::Text(t_mixed.clone())),
                    Rc::new(Element::Text(t_empty.clone())),
                    Rc::new(Element::TextPath(tp_mixed.clone())),
                    Rc::new(Element::TextPath(tp_bold.clone())),
                    Rc::new(r.clone()),
                    Rc::new(Element::Text(t_under.clone())),
                ],
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
                color: None,
            })],
            selected_layer: 0,
            selection: indices.iter().map(|&i| ElementSelection::all(vec![0, i])).collect(),
            ..Document::default()
        };

        // Single mixed text selected as object
        let v_mixed = live_values(&doc_sel(&[0]));
        assert!(v_mixed["style_name"].is_null());
        assert_eq!(v_mixed["font_family"], "Helvetica");
        assert_eq!(v_mixed["font_size"], 30.0);

        // Empty-pieces text keeps its own settings
        let v_empty = live_values(&doc_sel(&[1]));
        assert_eq!(v_empty["font_family"], "Georgia");
        assert_eq!(v_empty["style_name"], "Bold");
        assert_eq!(v_empty["underline"], true);

        // TextPath with mixed pieces vs all-Bold pieces
        let v_tp_mixed = live_values(&doc_sel(&[2]));
        assert!(v_tp_mixed["style_name"].is_null());
        assert_eq!(v_tp_mixed["font_size"], 30.0);
        let v_tp_bold = live_values(&doc_sel(&[3]));
        assert_eq!(v_tp_bold["style_name"], "Bold");

        // Multi-selection: two texts sharing Bold & underline (t_empty + t_under), differing family & size
        let v_two = live_values(&doc_sel(&[1, 5]));
        assert_eq!(v_two["style_name"], "Bold");
        assert_eq!(v_two["underline"], true);
        assert!(v_two["font_family"].is_null());
        assert!(v_two["font_size"].is_null());

        // Multi-selection: rect + mixed text skips rect and reads the text's pieces
        let v_rect_text = live_values(&doc_sel(&[4, 0]));
        assert!(v_rect_text["style_name"].is_null());
        assert_eq!(v_rect_text["font_size"], 30.0);

        // Non-text alone still returns empty
        assert!(live_values(&doc_sel(&[4])).is_empty());
    }

    /// Row 912 write half: object-selection press updates pieces across two
    /// texts in one undo step, works on TextPath, preserves sibling settings
    /// and paragraph markers, clears numeric shift on Superscript, and pushes
    /// no undo step when nothing changes.
    #[test]
    fn object_press_updates_pieces_siblings_markers_textpath_and_undo() {
        use std::rc::Rc;
        use crate::document::document::{Document, ElementSelection};
        use crate::document::model::Model;
        use crate::geometry::element::{
            CommonProps, Element, LayerElem, PathCommand, TextElem, TextPathElem,
        };
        use crate::geometry::tspan::Tspan;

        // 0: text with bold word, strikethrough word, shifted word, and paragraph marker
        let mut t1 = TextElem::from_string(
            0.0, 0.0, "", "Helvetica", 30.0, "normal", "normal", "", 0.0, 0.0,
            None, None, CommonProps::default(),
        );
        let marker = Tspan {
            id: 1,
            content: String::new(),
            jas_role: Some("paragraph".into()),
            text_align: Some("center".into()),
            ..Tspan::default_tspan()
        };
        t1.tspans = vec![
            Tspan { id: 0, content: "Hello ".into(), ..Tspan::default_tspan() },
            marker.clone(),
            Tspan {
                id: 2,
                content: "World".into(),
                font_weight: Some("bold".into()),
                text_decoration: Some(vec!["line-through".into()]),
                baseline_shift: Some(5.0),
                ..Tspan::default_tspan()
            },
        ];

        // 1: TextPath with a bold piece
        let mut tp = TextPathElem::from_string(
            vec![PathCommand::MoveTo { x: 0.0, y: 80.0 }, PathCommand::LineTo { x: 200.0, y: 80.0 }],
            "", 0.0, "Helvetica", 30.0, "normal", "normal", "",
            None, None, CommonProps::default(),
        );
        tp.tspans = vec![
            Tspan { id: 0, content: "ab".into(), font_weight: Some("bold".into()), ..Tspan::default_tspan() },
            Tspan { id: 1, content: "cd".into(), ..Tspan::default_tspan() },
        ];

        let doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![Rc::new(Element::Text(t1)), Rc::new(Element::TextPath(tp))],
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
                color: None,
            })],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0]), ElementSelection::all(vec![0, 1])],
            ..Document::default()
        };
        let mut model = Model::new(doc, None);
        assert!(!model.can_undo());

        // 1. Regular across both selected elements (1 undo step): bold gone, marker & strikethrough stay.
        let mut cp = panel();
        cp.style_name = "Regular".into();
        assert!(apply_to_selection(&mut model, &cp, "style_name"));
        assert!(model.can_undo());
        if let Some(Element::Text(t)) = model.document().get_element(&vec![0, 0]) {
            assert_eq!(t.tspans.len(), 3, "paragraph marker stays intact");
            assert_eq!(t.tspans[1].jas_role.as_deref(), Some("paragraph"));
            assert_eq!(t.tspans[1].text_align.as_deref(), Some("center"));
            assert!(t.tspans[2].font_weight.is_none(), "bold cleared");
            assert_eq!(t.tspans[2].text_decoration.as_deref(), Some(&["line-through".to_string()][..]));
        } else {
            panic!("expected Text");
        }
        if let Some(Element::TextPath(tp_now)) = model.document().get_element(&vec![0, 1]) {
            assert_eq!(tp_now.tspans.len(), 1, "merged into one plain piece");
            assert_eq!(tp_now.tspans[0].content, "abcd");
            assert!(tp_now.tspans[0].font_weight.is_none());
        } else {
            panic!("expected TextPath");
        }

        // 2. Pressing Regular a second time changes nothing and pushes NO undo step.
        model.undo();
        assert!(!model.can_undo(), "one undo step undid both elements");
        assert!(apply_to_selection(&mut model, &cp, "style_name"));
        let mut clean_model = Model::new(model.document().clone(), None);
        assert!(!apply_to_selection(&mut clean_model, &cp, "style_name"));
        assert!(!clean_model.can_undo(), "no-op press must push no undo step");

        // 3. Underline preserves the piece's own strikethrough; Superscript drops its 5pt shift.
        cp.underline = true;
        assert!(apply_to_selection(&mut model, &cp, "underline"));
        if let Some(Element::Text(t)) = model.document().get_element(&vec![0, 0]) {
            assert_eq!(t.text_decoration, "underline");
            assert_eq!(
                t.tspans[2].text_decoration.as_deref(),
                Some(&["line-through".to_string(), "underline".to_string()][..]),
            );
        }
        cp.superscript = true;
        assert!(apply_to_selection(&mut model, &cp, "superscript"));
        if let Some(Element::Text(t)) = model.document().get_element(&vec![0, 0]) {
            assert_eq!(t.baseline_shift, "super");
            assert!(t.tspans[2].baseline_shift.is_none(), "5pt shift dropped under super");
        }
        assert_eq!(live_values(model.document())["superscript"], true);
    }
}
