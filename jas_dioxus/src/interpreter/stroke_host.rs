//! The Stroke panel's write to the selection, hosted without a web dependency
//! (FB wave 2b, W2b-4).
//!
//! A Stroke panel edit names the field the person committed, and only the
//! attribute GROUP that field owns is written to each selected element (the
//! law is `transcripts/STROKE.md`, the table is
//! `workspace_interpreter/stroke_law.py`). This module is the ONE Rust
//! implementation of that write. The web app calls it from
//! `AppState::apply_stroke_panel_to_selection` with the panel struct it
//! keeps. The engine calls it from its effect host with a
//! [`StrokePanelState`] read out of its store by
//! [`StrokePanelState::from_store`], as the reference's `stroke_panel_state`
//! reads it.

use crate::document::controller::Controller;
use crate::document::model::Model;
use crate::geometry::element::{ArrowAlign, Arrowhead, LineCap, LineJoin, Stroke, StrokeAlign};
use crate::interpreter::state_store::StateStore;

/// The Stroke panel's id: the store scope its fields live in.
pub const STROKE_PANEL: &str = "stroke_panel_content";

/// The Stroke panel's fields that describe a stroke, as the panel shows them:
/// the web dock's overlay (`dock_panel::build_live_panel_overrides`, the stroke
/// block) and Swift's `strokePanelLiveOverrides`, key for key. The stroke is
/// the selection's, and with none to show it is `default`, the one the next
/// line takes. With no default either the map is empty, and the panel shows
/// its stored state. The engine's scope (`panel_scope::engine_scope_open`)
/// overlays it, so a `disabled` bind reads the join that is shown.
///
/// `own` is the panel's stored state. Only the dash lengths need it: a length
/// that is typed and not painted yet is shown from there
/// ([`StrokePanelState::shown`]).
pub fn live_values(doc: &crate::document::document::Document, own: &StrokePanelState, default: Option<Stroke>)
    -> serde_json::Map<String, serde_json::Value> {
    use crate::document::controller::{
        selection_panel_strokes, selection_stroke_for_panel, selection_stroke_panel_summary,
    };
    use serde_json::{json, Value};
    let mut m = serde_json::Map::new();
    if selection_panel_strokes(doc).1 {
        let ps = selection_stroke_panel_summary(doc);
        m.insert("weight".into(), ps.width.map_or(Value::Null, |w| json!(w)));
        m.insert("cap".into(), Value::String(ps.linecap.map_or("", |c| match c {
            LineCap::Butt => "butt", LineCap::Round => "round", LineCap::Square => "square",
        }).into()));
        m.insert("join".into(), Value::String(ps.linejoin.map_or("", |j| match j {
            LineJoin::Miter => "miter", LineJoin::Round => "round", LineJoin::Bevel => "bevel",
        }).into()));
        m.insert("miter_limit".into(), ps.miter_limit.map_or(Value::Null, |v| json!(v)));
        m.insert("align_stroke".into(), Value::String(ps.align.map_or("", |a| match a {
            StrokeAlign::Center => "center", StrokeAlign::Inside => "inside", StrokeAlign::Outside => "outside",
        }).into()));
        m.extend(own.sharing(&ps).dash_fields());
        if ps.dash_pattern.is_none() {
            m.extend(StrokePanelState::DASH_FIELDS[2..].iter().map(|f| f.to_string())
                .zip(ps.dash_lengths.map(|v| json!(v))));
        }
        m.insert("dashed".into(), ps.dashed.map_or(Value::Null, Value::Bool));
        m.insert("dash_align_anchors".into(), ps.dash_align_anchors.map_or(Value::Null, Value::Bool));
        m.insert("start_arrowhead".into(), Value::String(ps.start_arrow.map_or("", |a| a.as_str()).into()));
        m.insert("end_arrowhead".into(), Value::String(ps.end_arrow.map_or("", |a| a.as_str()).into()));
        m.insert("start_arrowhead_scale".into(), ps.start_arrow_scale.map_or(Value::Null, |v| json!(v)));
        m.insert("end_arrowhead_scale".into(), ps.end_arrow_scale.map_or(Value::Null, |v| json!(v)));
        m.insert("arrow_align".into(), Value::String(ps.arrow_align.map_or("", |a| match a {
            ArrowAlign::CenterAtEnd => "center_at_end", ArrowAlign::TipAtEnd => "tip_at_end",
        }).into()));
        return m;
    }
    let Some(s) = selection_stroke_for_panel(doc).or(default) else { return m };
    m.insert("weight".into(), json!(s.width));
    m.insert("cap".into(), Value::String(match s.linecap {
        LineCap::Butt => "butt", LineCap::Round => "round", LineCap::Square => "square",
    }.into()));
    m.insert("join".into(), Value::String(match s.linejoin {
        LineJoin::Miter => "miter", LineJoin::Round => "round", LineJoin::Bevel => "bevel",
    }.into()));
    m.insert("start_arrowhead".into(), Value::String(s.start_arrow.as_str().into()));
    m.insert("end_arrowhead".into(), Value::String(s.end_arrow.as_str().into()));
    m.insert("start_arrowhead_scale".into(), json!(s.start_arrow_scale));
    m.insert("end_arrowhead_scale".into(), json!(s.end_arrow_scale));
    m.insert("arrow_align".into(), Value::String(match s.arrow_align {
        ArrowAlign::CenterAtEnd => "center_at_end", ArrowAlign::TipAtEnd => "tip_at_end",
    }.into()));
    m.insert("miter_limit".into(), json!(s.miter_limit));
    m.insert("align_stroke".into(), Value::String(match s.align {
        StrokeAlign::Center => "center", StrokeAlign::Inside => "inside", StrokeAlign::Outside => "outside",
    }.into()));
    m.extend(own.showing(&s).dash_fields());
    m
}

/// The global `state.*` keys whose write reaches the selection (A11): the
/// reference's `STROKE_RENDER_KEYS` (`workspace_interpreter/effects.py`), in
/// its order. Swift keeps the same list. A test reads the reference's literal
/// and requires this one to equal it, so the copy cannot drift.
///
/// The trigger is the GLOBAL write. A stroke behavior writes both
/// `set_panel_state cap` and `set stroke_cap`, the panel's `init:` two-way
/// binds every field to its global, and `set_stroke_cap` says in its own
/// description that the global write "propagates to the selection".
pub const STROKE_RENDER_KEYS: &[&str] = &[
    "stroke_cap", "stroke_join", "stroke_width", "stroke_miter_limit",
    "stroke_dashed", "stroke_dash_1", "stroke_gap_1",
    "stroke_dash_2", "stroke_gap_2", "stroke_dash_3", "stroke_gap_3",
    "stroke_dash_align_anchors",
    "stroke_align", "stroke_start_arrowhead", "stroke_end_arrowhead",
    "stroke_start_arrowhead_scale", "stroke_end_arrowhead_scale",
    "stroke_arrow_align", "stroke_profile", "stroke_profile_flipped",
];

/// True when a write to the global `key` applies to the selection.
pub fn is_render_key(key: &str) -> bool {
    STROKE_RENDER_KEYS.contains(&key)
}

/// Stroke panel state fields that sync with global state and the selection.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokePanelState {
    /// The Weight input's committed value, in points. THE source of the
    /// width a weight edit applies (`StrokeEditGroup::Width`).
    ///
    /// This used to have no slot at all: the weight commit wrote straight
    /// into `app_default_stroke.width` / the tab default and the apply read
    /// it back from there, so with no default stroke (after picking the None
    /// stroke swatch) the commit was DROPPED and typing a weight was a
    /// silent no-op — while Swift, which reads its panel-scope `weight`
    /// first, applied it. Both ports now read the panel-committed value.
    pub weight: f64,
    pub cap: String,
    pub join: String,
    pub miter_limit: f64,
    pub align: String,
    pub dashed: bool,
    pub dash_1: f64,
    pub gap_1: f64,
    pub dash_2: Option<f64>,
    pub gap_2: Option<f64>,
    pub dash_3: Option<f64>,
    pub gap_3: Option<f64>,
    pub dash_align_anchors: bool,
    pub start_arrowhead: String,
    pub end_arrowhead: String,
    pub start_arrowhead_scale: f64,
    pub end_arrowhead_scale: f64,
    pub link_arrowhead_scale: bool,
    pub arrow_align: String,
    pub profile: String,
    pub profile_flipped: bool,
}

impl StrokePanelState {
    /// The panel's fields, as `stroke.yaml` declares them under `state:`. A
    /// test requires this to be the declared list.
    pub const FIELDS: [&'static str; 21] = [
        "weight", "cap", "join", "miter_limit", "align_stroke", "dashed",
        "dash_1", "gap_1", "dash_2", "gap_2", "dash_3", "gap_3",
        "dash_align_anchors", "start_arrowhead", "end_arrowhead",
        "start_arrowhead_scale", "end_arrowhead_scale", "link_arrowhead_scale",
        "arrow_align", "profile", "profile_flipped",
    ];

    /// The fields that show how a stroke is dashed: the box and the six
    /// lengths in the order of the pattern, which are
    /// [`StrokeEditGroup::Dash`], and the anchors, [`StrokeEditGroup::DashAnchors`].
    pub const DASH_FIELDS: [&'static str; 8] = [
        "dashed", "dash_align_anchors", "dash_1", "gap_1", "dash_2", "gap_2", "dash_3", "gap_3",
    ];

    /// The dash fields' values, a blank length as null.
    pub fn dash_fields(&self) -> [(String, serde_json::Value); 8] {
        let l = self.lengths().map(|v| serde_json::json!(v));
        let [d1, g1, d2, g2, d3, g3] = l;
        let mut names = Self::DASH_FIELDS.into_iter().map(String::from);
        [self.dashed.into(), self.dash_align_anchors.into(), d1, g1, d2, g2, d3, g3]
            .map(|v| (names.next().unwrap_or_default(), v))
    }

    fn lengths(&self) -> [Option<f64>; 6] {
        [Some(self.dash_1), Some(self.gap_1), self.dash_2, self.gap_2, self.dash_3, self.gap_3]
    }

    /// The pattern these lengths paint once the box is ticked, and how many of
    /// it count. A blank pair ends it, as the reference's loop `break`s
    /// (`stroke_law.py`, `_panel_dash`): pair 3 counts only after a whole pair
    /// 2, never at slots 4 and 5 behind a zero pair.
    fn painted(&self) -> ([f64; 6], usize) {
        let mut pattern = [0.0f64; 6];
        (pattern[0], pattern[1]) = (self.dash_1, self.gap_1);
        let mut n = 2;
        for (d, g) in [(self.dash_2, self.gap_2), (self.dash_3, self.gap_3)] {
            let (Some(d), Some(g)) = (d, g) else { break };
            (pattern[n], pattern[n + 1]) = (d, g);
            n += 2;
        }
        (pattern, n)
    }

    /// The panel as it stands beside the selection of `doc`: its dash fields
    /// are the selected stroke's (STROKE.md, "The display side has its own
    /// rule"), with no stroke selected those of `default`, and without that
    /// its own. A dash edit starts from this, since it writes the whole
    /// pattern.
    pub fn shown(&self, doc: &crate::document::document::Document, default: Option<Stroke>) -> Self {
        use crate::document::controller::{
            selection_panel_strokes, selection_stroke_for_panel, selection_stroke_panel_summary,
        };
        if selection_panel_strokes(doc).1 {
            return self.sharing(&selection_stroke_panel_summary(doc));
        }
        selection_stroke_for_panel(doc).or(default).map_or_else(|| self.clone(), |s| self.showing(&s))
    }

    /// The panel as a dash edit beside strokes that differ starts from it: the
    /// dash fields they share. A blank box or anchors button starts as an
    /// unpressed one does, a blank first pair is the panel's own, and a blank
    /// other length is none.
    fn sharing(&self, ps: &crate::document::controller::StrokePanelSummary) -> Self {
        let mut sp = self.with_dashes(ps.dashed == Some(true), ps.dash_align_anchors == Some(true),
                                      ps.dash_pattern.as_deref().unwrap_or_default());
        if ps.dash_pattern.is_none() {
            let [d1, g1, d2, g2, d3, g3] = ps.dash_lengths;
            (sp.dash_1, sp.gap_1) = (d1.unwrap_or(self.dash_1), g1.unwrap_or(self.gap_1));
            (sp.dash_2, sp.gap_2, sp.dash_3, sp.gap_3) = (d2, g2, d3, g3);
        }
        sp
    }

    /// The panel with the dash fields of the stroke `s`.
    fn showing(&self, s: &Stroke) -> Self {
        self.with_dashes(s.dash_len > 0, s.dash_align_anchors, s.dash_array())
    }

    /// Without a pattern the lengths stay the panel's own, which are what
    /// ticking the box gives. A pattern of an odd number of lengths goes round
    /// twice, as it is painted, and a length behind the pattern is blank, but
    /// for what is typed and not painted yet: while the panel's own painted
    /// lengths ARE this pattern, its other lengths stay shown.
    fn with_dashes(&self, dashed: bool, dash_align_anchors: bool, given: &[f64]) -> Self {
        let mut sp = Self { dashed, dash_align_anchors, ..self.clone() };
        if given.is_empty() {
            return sp;
        }
        let round = if given.len() % 2 == 1 { 2 } else { 1 };
        let pattern: Vec<f64> = given.iter().copied().cycle().take((given.len() * round).min(6)).collect();
        let (own, n) = self.painted();
        let typed = if own[..n] == pattern[..] { self.lengths() } else { [None; 6] };
        let at = |i: usize| pattern.get(i).copied().or(typed[i]);
        sp.dash_1 = pattern[0];
        sp.gap_1 = pattern[1];
        (sp.dash_2, sp.gap_2, sp.dash_3, sp.gap_3) = (at(2), at(3), at(4), at(5));
        sp
    }

    /// The panel as the store holds it, in the reference's order
    /// (`effects.py`, `stroke_panel_state`): the panel scope first, because
    /// every in-panel write lands there; then the flat global, for writers
    /// outside the panel; then the declared default. A null is absent at each
    /// step. Two globals are not `stroke_<field>`: weight's is `stroke_width`,
    /// and `align_stroke` reads `stroke_align_stroke` and then `stroke_align`.
    ///
    /// ⚠️ One difference from the reference, stated: its weight has no
    /// default (a missing weight builds on the default stroke's width), and
    /// here it is 1, as in the web app's struct. The engine seeds the panel
    /// scope from its declared state, which holds a weight, so the case does
    /// not arise there.
    pub fn from_store(store: &StateStore) -> Self {
        let mut sp = Self::default();
        for field in Self::FIELDS {
            let globals: &[&str] = match field {
                "weight" => &["stroke_width"],
                "align_stroke" => &["stroke_align_stroke", "stroke_align"],
                _ => &[],
            };
            let flat = format!("stroke_{field}");
            let globals = if globals.is_empty() { vec![flat.as_str()] } else { globals.to_vec() };
            let panel = store.get_panel(STROKE_PANEL, field);
            let value = std::iter::once(panel)
                .chain(globals.into_iter().map(|g| store.get(g)))
                .find(|v| !v.is_null());
            if let Some(v) = value {
                sp.set_field(field, v);
            }
        }
        sp
    }

    /// Write ONE panel field from a YAML-interpreted value. Keys are the
    /// panel-scope names (`cap`, `weight`, ...). A value of the wrong type,
    /// and an unknown key, write nothing. The three optional dash pairs take
    /// `null` as "unused".
    pub fn set_field(&mut self, key: &str, val: &serde_json::Value) {
        let sp = self;
        match key {
            "cap" => { if let Some(s) = val.as_str() { sp.cap = s.into(); } }
            "join" => { if let Some(s) = val.as_str() { sp.join = s.into(); } }
            "miter_limit" => { if let Some(n) = val.as_f64() { sp.miter_limit = n; } }
            "align_stroke" => { if let Some(s) = val.as_str() { sp.align = s.into(); } }
            "dashed" => { if let Some(b) = val.as_bool() { sp.dashed = b; } }
            "dash_1" => { if let Some(n) = val.as_f64() { sp.dash_1 = n; } }
            "gap_1" => { if let Some(n) = val.as_f64() { sp.gap_1 = n; } }
            "dash_2" => { sp.dash_2 = val.as_f64(); }
            "gap_2" => { sp.gap_2 = val.as_f64(); }
            "dash_3" => { sp.dash_3 = val.as_f64(); }
            "gap_3" => { sp.gap_3 = val.as_f64(); }
            "dash_align_anchors" => { if let Some(b) = val.as_bool() { sp.dash_align_anchors = b; } }
            "start_arrowhead" => { if let Some(s) = val.as_str() { sp.start_arrowhead = s.into(); } }
            "end_arrowhead" => { if let Some(s) = val.as_str() { sp.end_arrowhead = s.into(); } }
            "start_arrowhead_scale" => { if let Some(n) = val.as_f64() { sp.start_arrowhead_scale = n; } }
            "end_arrowhead_scale" => { if let Some(n) = val.as_f64() { sp.end_arrowhead_scale = n; } }
            "link_arrowhead_scale" => { if let Some(b) = val.as_bool() { sp.link_arrowhead_scale = b; } }
            "arrow_align" => { if let Some(s) = val.as_str() { sp.arrow_align = s.into(); } }
            "profile" => { if let Some(s) = val.as_str() { sp.profile = s.into(); } }
            "profile_flipped" => { if let Some(b) = val.as_bool() { sp.profile_flipped = b; } }
            // The committed weight lives on the panel state like every other
            // field; `apply_stroke_panel_to_selection` reads it from there.
            "weight" => { if let Some(n) = val.as_f64() { sp.weight = n; } }
            _ => {}
        }
    }
}

impl Default for StrokePanelState {
    fn default() -> Self {
        Self {
            weight: 1.0,
            cap: "butt".into(),
            join: "miter".into(),
            miter_limit: 10.0,
            align: "center".into(),
            dashed: false,
            dash_1: 12.0,
            gap_1: 12.0,
            dash_2: None,
            gap_2: None,
            dash_3: None,
            gap_3: None,
            dash_align_anchors: false,
            start_arrowhead: "none".into(),
            end_arrowhead: "none".into(),
            start_arrowhead_scale: 100.0,
            end_arrowhead_scale: 100.0,
            link_arrowhead_scale: false,
            arrow_align: "tip_at_end".into(),
            profile: "uniform".into(),
            profile_flipped: false,
        }
    }
}

/// The stroke attributes ONE Stroke-panel field owns.
///
/// A panel edit must write only the group it touched and preserve every
/// other attribute from the element (see
/// `AppState::apply_stroke_panel_to_selection`). Fields that move
/// together stay in one group, and only where that is forced: the dash
/// inputs and the dashed toggle are one pattern because a dash array
/// cannot be written a slot at a time. The anchors flag is no length and
/// stands alone: in the dash group a press of it wrote one pattern to every
/// stroke selected.
///
/// The two arrowhead scales are NOT one group. They used to be, on the
/// reasoning that the link-scales button moves them together — but the
/// chain mirrors by COMMITTING the sibling field (`stroke.yaml` arrow-scale
/// on_change), which applies through that field's own group. The wide group
/// bought nothing and cost an UNLINKED scale edit stamping the panel's
/// sibling scale over the element's own.
///
/// Mirrors the reference `STROKE_EDIT_GROUPS`
/// (`workspace_interpreter/stroke_law.py`), which states the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeEditGroup {
    Width,
    Cap,
    Join,
    MiterLimit,
    Align,
    Dash,
    DashAnchors,
    StartArrow,
    EndArrow,
    StartArrowScale,
    EndArrowScale,
    ArrowAlign,
    /// Width profile only — the Stroke struct itself is untouched.
    Profile,
}

/// A Stroke-panel field key normalized to its panel-scope name.
///
/// The flat GLOBAL keys a YAML `set:` effect writes carry a `stroke_`
/// prefix (`stroke_cap`); the panel scope does not (`cap`). The weight
/// input is the one asymmetric pair: its global is `stroke_width` while its
/// panel field is `weight`.
///
/// This normalization belongs in production, not in a test harness. The
/// corpus's `*_global_key` vectors assert that the flat form reaches the
/// same group, and the Rust arm used to do the stripping itself — so those
/// vectors passed VACUOUSLY here while genuinely pinning the reference and
/// Swift, both of which normalize in production (`stroke_field_name` /
/// `strokeFieldName`). Mirrors them.
pub fn stroke_field_name(key: &str) -> &str {
    let name = key.strip_prefix("stroke_").unwrap_or(key);
    if name == "width" { "weight" } else { name }
}

impl StrokeEditGroup {
    /// Map a Stroke-panel field key to the group it owns. Accepts both the
    /// PANEL key (`"cap"` — what `renderer::set_stroke_field` writes) and
    /// the flat GLOBAL key (`"stroke_cap"` — what a YAML `set:` effect
    /// writes). `None` means the key owns no element attribute, so editing
    /// it writes nothing to the selection.
    pub fn from_field(key: &str) -> Option<Self> {
        Some(match stroke_field_name(key) {
            "weight" => Self::Width,
            "cap" => Self::Cap,
            "join" => Self::Join,
            "miter_limit" => Self::MiterLimit,
            "align_stroke" | "align" => Self::Align,
            "dashed" | "dash_1" | "gap_1" | "dash_2" | "gap_2" | "dash_3"
            | "gap_3" => Self::Dash,
            "dash_align_anchors" => Self::DashAnchors,
            "start_arrowhead" => Self::StartArrow,
            "end_arrowhead" => Self::EndArrow,
            "start_arrowhead_scale" => Self::StartArrowScale,
            "end_arrowhead_scale" => Self::EndArrowScale,
            // `link_arrowhead_scale` is a UI-only flag: the chain button
            // mirrors one scale onto the other by committing the SIBLING
            // scale field, which applies through that field's own group.
            // Toggling the chain itself must not touch the document (it
            // would push an undo step that changes nothing).
            "arrow_align" => Self::ArrowAlign,
            "profile" | "profile_flipped" => Self::Profile,
            _ => return None,
        })
    }
}

/// Overwrite `base`'s `group` attributes from the Stroke panel state,
/// leaving every other attribute of `base` untouched. `committed_width`
/// is the weight input's committed value and is read only for
/// [`StrokeEditGroup::Width`].
pub fn stroke_with_group(
    base: Stroke, sp: &StrokePanelState, group: StrokeEditGroup, committed_width: f64,
) -> Stroke {
    let mut s = base;
    match group {
        StrokeEditGroup::Width => s.width = committed_width,
        StrokeEditGroup::Cap => {
            s.linecap = match sp.cap.as_str() {
                "round" => LineCap::Round,
                "square" => LineCap::Square,
                _ => LineCap::Butt,
            };
        }
        StrokeEditGroup::Join => {
            s.linejoin = match sp.join.as_str() {
                "round" => LineJoin::Round,
                "bevel" => LineJoin::Bevel,
                _ => LineJoin::Miter,
            };
        }
        StrokeEditGroup::MiterLimit => s.miter_limit = sp.miter_limit,
        StrokeEditGroup::Align => {
            s.align = match sp.align.as_str() {
                "inside" => StrokeAlign::Inside,
                "outside" => StrokeAlign::Outside,
                _ => StrokeAlign::Center,
            };
        }
        StrokeEditGroup::Dash => {
            let (pattern, n) = if sp.dashed { sp.painted() } else { ([0.0; 6], 0) };
            s.dash_pattern = pattern;
            s.dash_len = n as u8;
        }
        StrokeEditGroup::DashAnchors => s.dash_align_anchors = sp.dash_align_anchors,
        StrokeEditGroup::StartArrow => s.start_arrow = Arrowhead::from_str(&sp.start_arrowhead),
        StrokeEditGroup::EndArrow => s.end_arrow = Arrowhead::from_str(&sp.end_arrowhead),
        // Each scale is its own group: an unlinked edit of one must not
        // stamp the panel's sibling scale onto the element.
        StrokeEditGroup::StartArrowScale => s.start_arrow_scale = sp.start_arrowhead_scale,
        StrokeEditGroup::EndArrowScale => s.end_arrow_scale = sp.end_arrowhead_scale,
        StrokeEditGroup::ArrowAlign => {
            s.arrow_align = if sp.arrow_align == "center_at_end" {
                ArrowAlign::CenterAtEnd
            } else {
                ArrowAlign::TipAtEnd
            };
        }
        // The profile lives in the element's width points, not the Stroke.
        StrokeEditGroup::Profile => {}
    }
    s
}

/// Apply ONE Stroke-panel edit to the selected element(s) of `model`, and to
/// the new-element default.
///
/// `edited` is the field the person just committed, in either spelling
/// ([`stroke_field_name`]). Only that field's [`StrokeEditGroup`] is taken
/// from `sp`; every other stroke attribute is preserved from the element being
/// edited, per element. An element with no stroke builds on the fallback: the
/// first selected element's stroke, else the default. A key that owns no group
/// writes nothing.
///
/// The default is the open document's, the one the panel shows and the next line
/// takes. The web app's app-wide default is not asked: it can be the stroke of
/// another document, where this one was given None (row 804). With no selected
/// stroke and no default the panel alone changes (STROKE.md). The return value
/// is the new default when one was written, which the web app stores back as its
/// app-wide default; `model.default_stroke` is written here.
///
/// Why field-scoped: this used to rebuild the whole Stroke from panel state on
/// every edit and read `width` from the app / tab DEFAULT stroke. That made
/// the weight input work at the cost of resetting a selected 5pt line to 1pt
/// whenever ANY other control was touched (JYH, 2026-07-24). Gating the width
/// write to the weight edit itself removes the ordering problem entirely:
/// nothing else reads the committed weight, so nothing else can clobber it.
/// Cap / join were the same shape (the panel DISPLAYS them from the element
/// via `dock_panel::build_live_panel_overrides`, so re-imposing panel state on
/// an unrelated edit contradicted what the person saw), and the dash /
/// arrowhead / profile groups were re-stamped from stale panel state on every
/// edit.
pub fn apply_stroke_panel_to_selection(
    model: &mut Model,
    sp: &StrokePanelState,
    edited: &str,
) -> Option<Stroke> {
    let group = StrokeEditGroup::from_field(edited)?;
    let sel_stroke = {
        let doc = model.document();
        doc.selection.first()
            .and_then(|es| doc.get_element(&es.path))
            .and_then(|e| e.stroke().cloned())
            .or_else(|| {
                crate::document::controller::selection_effective_strokes(doc)
                    .0
                    .into_iter()
                    .flatten()
                    .next()
            })
    };
    let default_stroke = model.default_stroke;
    // Nothing to build on: no selected stroke and no default.
    let fallback = sel_stroke.or(default_stroke)?;
    // The weight input's committed value, read ONLY for a weight edit. It
    // comes from the PANEL field, not from the default stroke: the default can
    // be absent (the None stroke swatch), which used to drop the commit and
    // make a weight edit a silent no-op.
    let committed_width = sp.weight;
    // Width profiles are re-derived only when the edit can change them: the
    // profile shape / flip, or the weight they scale with.
    let profile_edit = matches!(group, StrokeEditGroup::Width | StrokeEditGroup::Profile);
    if !model.document().selection.is_empty() {
        // A weight edit gives every leaf the committed width, so the profile
        // scales by it; any other edit leaves each leaf its own width, so the
        // profile scales by THAT (per leaf, in the setter).
        let width_override = (group == StrokeEditGroup::Width).then_some(committed_width);
        let fallback_width = sel_stroke.map(|s| s.width).unwrap_or(committed_width);
        // One undo step, or a part of the caller's (an action's batch).
        model.with_txn(|model| {
            Controller::map_selection_stroke(model, |el_stroke| {
                let base = el_stroke.unwrap_or(fallback);
                Some(stroke_with_group(base, sp, group, committed_width))
            });
            if profile_edit {
                Controller::set_selection_width_profile(model, |leaf| {
                    let w = width_override
                        .or_else(|| leaf.stroke().map(|s| s.width))
                        .unwrap_or(fallback_width);
                    crate::geometry::element::profile_to_width_points(&sp.profile, w, sp.profile_flipped)
                });
            }
        });
    }
    // The new-element default takes the SAME field-scoped edit, built on the
    // default stroke — never on the selected element, whose width / colour
    // must not leak into what the next element gets.
    let new_default = edited_default(default_stroke.unwrap_or(fallback), sp, edited)?;
    model.default_stroke = Some(new_default);
    Some(new_default)
}

/// `default` after the edit of the panel field `edited`: what the next line
/// takes. `None` for a field that no stroke wears.
pub fn edited_default(default: Stroke, sp: &StrokePanelState, edited: &str) -> Option<Stroke> {
    Some(stroke_with_group(default, sp, StrokeEditGroup::from_field(edited)?, sp.weight))
}

/// What a drawn shape wears, in the words of a `draw` step of
/// `test_fixtures/stroke_apply/paint_in_hand.json`: its fill, its stroke, and
/// each further field that `asked` names. The web's runner and the engine's
/// both read a shape by this.
#[cfg(test)]
pub(crate) fn paint_drawn(made: &crate::geometry::element::Element, asked: &serde_json::Value) -> serde_json::Value {
    use crate::geometry::element::Color;
    use serde_json::json;
    let hex = |c: Color| format!("#{}", c.to_hex());
    let stroke = made.stroke().cloned();
    let mut got = json!({"fill": made.fill().map(|f| hex(f.color)), "stroke": stroke.map(|s| hex(s.color))});
    for key in asked.as_object().unwrap().keys().filter(|k| *k != "fill" && *k != "stroke") {
        let s = stroke.unwrap_or_else(|| Stroke::new(Color::BLACK, -1.0));
        got[key] = match key.as_str() {
            "width" => json!(s.width),
            "miter_limit" => json!(s.miter_limit),
            "end_arrow" => json!(s.end_arrow.as_str()),
            _ => panic!("nothing here reads {key}"),
        };
    }
    got
}

/// `test_fixtures/stroke_apply/panel_display.json`, driven through the doors
/// of whichever app implements [`display_corpus::Panel`]: the web's test is in
/// `renderer.rs`, the engine's in `ffi.rs`. The reference reads the same file
/// (`tests/test_stroke_panel_display.py`).
#[cfg(test)]
pub(crate) mod display_corpus {
    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{
        empty_text_elem, ArrowAlign, Arrowhead, Color, CommonProps, Element, GroupElem, LayerElem, LineCap, LineJoin, PathCommand, RectElem,
        Stroke, StrokeAlign, TextPathElem,
    };
    use crate::geometry::tspan::{Tspan, TspanStroke};
    use serde_json::{json, Map, Value};

    pub(crate) const LENGTHS: [&str; 6] = ["dash_1", "gap_1", "dash_2", "gap_2", "dash_3", "gap_3"];

    /// One Stroke panel beside one document.
    pub(crate) trait Panel {
        /// `own` is what the panel and its globals hold, and nothing is selected.
        fn open(own: &Map<String, Value>, doc: Document) -> Self;
        /// Select the elements at `at`, in that order.
        fn select(&mut self, at: &[usize]);
        /// What the panel shows of `field`.
        fn shown(&self, field: &str) -> Value;
        /// The rows that the panel's menu checks, by their labels.
        fn checked(&self) -> Vec<String>;
        /// The person's choice of the menu's row `label`.
        fn choose(&mut self, label: &str);
        /// The person's edit of `field`, by the control that makes it.
        fn commit(&mut self, field: &str, value: &Value);
        /// The person's click on the panel's `widget`.
        fn press(&mut self, widget: &str);
        /// The global of `field`; none in an app that reads its globals from
        /// the panel (`dock_panel::build_live_state_map`).
        fn global(&self, _field: &str) -> Option<Value> { None }
        fn doc(&self) -> Document;
        /// The app's default stroke; none, as after a pick of the None swatch.
        fn set_default(&mut self, stroke: Option<Stroke>);
        fn default(&self) -> Option<Stroke>;
        /// The default stroke held for the other documents, where it is not
        /// this one's; none in an app that holds no such.
        fn set_elsewhere(&mut self, _stroke: Option<Stroke>) {}
        fn elsewhere(&self) -> Option<Stroke> { None }
        fn undo(&mut self);
        fn redo(&mut self);
    }

    /// The global that the panel's `init:` binds `field` to.
    pub(crate) fn global_of(field: &str) -> String {
        match field {
            "align_stroke" => "stroke_align".into(),
            "weight" => "stroke_width".into(),
            _ => format!("stroke_{field}"),
        }
    }

    pub(crate) fn selection(at: &[usize]) -> Vec<ElementSelection> {
        at.iter().map(|i| ElementSelection::all(vec![0, *i])).collect()
    }

    /// The strokes of the element at `at`: a text has one for each letter.
    fn strokes(p: &impl Panel, at: usize) -> Vec<Option<Stroke>> {
        fn of(e: &Element) -> Vec<Option<Stroke>> {
            let letters = |tspans: &[Tspan], own: &Option<Stroke>| tspans.iter().flat_map(|ts| {
                vec![ts.effective_stroke(own); ts.content.chars().count()]
            }).collect();
            match e {
                Element::Group(g) => g.children.iter().flat_map(|c| of(c)).collect(),
                Element::Text(t) => letters(&t.tspans, &t.stroke),
                Element::TextPath(t) => letters(&t.tspans, &t.stroke),
                e => vec![e.stroke().copied()],
            }
        }
        of(p.doc().get_element(&vec![0, at]).unwrap())
    }

    fn stroke_of(spec: &Value) -> Option<Stroke> {
        let mut s = Stroke::new(Color::from_hex("#ff0000").unwrap(), 2.0);
        for (k, v) in spec.as_object().expect("a stroke is an object") {
            match k.as_str() {
                "miter_limit" => s.miter_limit = v.as_f64().unwrap(),
                "align" => s.align = match v.as_str().unwrap() {
                    "inside" => StrokeAlign::Inside,
                    "outside" => StrokeAlign::Outside,
                    other => panic!("align {other}"),
                },
                "dash" => for (i, n) in v.as_array().unwrap().iter().enumerate() {
                    s.dash_pattern[i] = n.as_f64().unwrap();
                    s.dash_len = i as u8 + 1;
                },
                "dash_align_anchors" => s.dash_align_anchors = v.as_bool().unwrap(),
                "width" => s.width = v.as_f64().unwrap(),
                "cap" if v == "round" => s.linecap = LineCap::Round,
                "join" if v == "bevel" => s.linejoin = LineJoin::Bevel,
                "arrows" if v == "simple_arrow" => {
                    (s.start_arrow, s.end_arrow) = (Arrowhead::SimpleArrow, Arrowhead::SimpleArrow);
                    (s.start_arrow_scale, s.end_arrow_scale) = (50.0, 50.0);
                }
                "start_arrow" => s.start_arrow = arrow_of(v),
                "end_arrow" => s.end_arrow = arrow_of(v),
                "start_scale" => s.start_arrow_scale = v.as_f64().unwrap(),
                "end_scale" => s.end_arrow_scale = v.as_f64().unwrap(),
                "arrow_align" if v == "center_at_end" => s.arrow_align = ArrowAlign::CenterAtEnd,
                "none" => return None,
                "empty" => {}
                other => panic!("an unknown stroke key: {other}"),
            }
        }
        Some(s)
    }

    /// `from_str` reads a word it does not know as no arrowhead.
    fn arrow_of(v: &Value) -> Arrowhead {
        let arrow = Arrowhead::from_str(v.as_str().unwrap());
        assert_eq!(arrow.as_str(), v, "an unknown arrowhead");
        arrow
    }

    fn rect_of(spec: &Value) -> Element {
        Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 9.0, height: 9.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: stroke_of(spec), common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        })
    }

    /// Selected before each mixed selection, and what a text wears that none
    /// of its letters does: nothing of it may be shown.
    fn before() -> Value {
        json!({"miter_limit": 3.0, "align": "inside", "dash": [9.0, 8.0, 7.0, 6.0],
               "dash_align_anchors": true, "cap": "round", "join": "bevel", "width": 9.0})
    }

    /// Selected before each mixed selection too: they fill or blank every field.
    fn first() -> [Value; 2] {
        let mut arrowed = before();
        arrowed["arrows"] = json!("simple_arrow");
        [arrowed, json!({"text": [{}, {"none": true}]})]
    }

    /// An entry of `strokes`: a rect, a text of a letter a stroke, or a group.
    fn element_of(spec: &Value) -> Element {
        if let Some(members) = spec["group"].as_array() {
            return Element::Group(GroupElem {
                children: members.iter().map(|m| std::rc::Rc::new(element_of(m))).collect(),
                common: CommonProps::default(), isolated_blending: false, knockout_group: false,
            });
        }
        let wears = spec.get("wears").cloned().unwrap_or_else(before);
        if let Some(letters) = spec["on_path"].as_array() {
            let d = vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::LineTo { x: 90.0, y: 0.0 }];
            let mut t = TextPathElem::from_string(d, "", 0.0, "sans-serif", 16.0, "normal", "normal", "none", None, stroke_of(&wears), CommonProps::default());
            t.tspans = tspans_of(letters);
            return Element::TextPath(t);
        }
        spec["text"].as_array().map_or_else(|| rect_of(spec), |s| text_of(s, &wears))
    }

    /// Each row, and each with a text once more with the text along a path.
    fn and_on_a_path(rows: &[Value]) -> Vec<Value> {
        rows.iter().flat_map(|c| {
            let (said, name) = (c.to_string(), c["name"].as_str().unwrap());
            let twin = said.contains("\"text\":").then(|| {
                let mut twin: Value = serde_json::from_str(&said.replace("\"text\":", "\"on_path\":")).unwrap();
                twin["name"] = json!(format!("{name}, on a path"));
                twin
            });
            [Some(c.clone()), twin].into_iter().flatten()
        }).collect()
    }

    /// A text of one letter for each stroke.
    fn text_of(specs: &[Value], wears: &Value) -> Element {
        let mut t = empty_text_elem(0.0, 0.0, 0.0, 0.0);
        t.stroke = stroke_of(wears);
        t.tspans = tspans_of(specs);
        Element::Text(t)
    }

    fn tspans_of(specs: &[Value]) -> Vec<Tspan> {
        specs.iter().enumerate().map(|(i, s)| Tspan {
            id: i as u32, content: if s["empty"] == true { "".into() } else { "A".into() },
            stroke: Some(stroke_of(s).map_or(TspanStroke::None, TspanStroke::Paint)), ..Tspan::default_tspan()
        }).collect()
    }

    fn doc_of(strokes: &[Value]) -> Document {
        doc_with(strokes.iter().map(element_of).collect())
    }

    fn doc_with(elements: Vec<Element>) -> Document {
        Document {
            layers: vec![Element::Layer(LayerElem {
                children: elements.into_iter().map(std::rc::Rc::new).collect(), isolated_blending: false, knockout_group: false,
                common: CommonProps { name: Some("L".into()), ..Default::default() },
                color: None, prints: true,
            })],
            ..Document::default()
        }
    }

    /// `3` and `3.0` are one length.
    fn norm(v: &Value) -> Value {
        v.as_f64().map_or_else(|| v.clone(), |n| json!(n))
    }

    fn over(own: &Value, more: &Value) -> Map<String, Value> {
        let mut m = own.as_object().unwrap().clone();
        m.extend(more.as_object().unwrap().clone());
        m
    }

    fn corpus() -> Value {
        serde_json::from_str(include_str!(concat!("../../../test_fixtures/", "stroke_apply/panel_display.json"))).unwrap()
    }

    /// Where the panel shows not `want`, or its menu checks not the cap and the join shown.
    fn differs<P: Panel>(p: &P, want: &Map<String, Value>, when: &str) -> Vec<String> {
        static MENU: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| corpus()["menu"].take());
        let row = |f: &str| p.shown(f).as_str().and_then(|v| MENU[f][v].as_str());
        let (rows, checked) = (["cap", "join"].into_iter().filter_map(row).collect::<Vec<_>>(), p.checked());
        let menu = (checked != rows).then(|| format!("{when}: the menu checks {checked:?}, not {rows:?}"));
        want.iter().filter(|(f, w)| norm(&p.shown(f)) != norm(w))
            .map(|(f, w)| format!("{when}: {f} shows {}, not {w}", p.shown(f)))
            .chain(menu).collect()
    }

    /// Every case, edit and typed sequence; every difference in one message.
    pub(crate) fn run<P: Panel>() {
        let corpus = corpus();
        let part = |k: &str, floor: usize| {
            let rows = corpus[k].as_array().unwrap().clone();
            assert!(rows.len() >= floor, "{k}: {} rows", rows.len());
            and_on_a_path(&rows)
        };
        let own = &corpus["own"];
        let own_map = own.as_object().unwrap();
        let mut bad: Vec<String> = vec![];
        for c in part("cases", 12) {
            let name = c["name"].as_str().unwrap();
            let mut p = P::open(own_map, doc_of(&[c["stroke"].clone(), json!({})]));
            bad.extend(differs(&p, own_map, &format!("{name}, nothing selected")));
            p.select(&[0]);
            bad.extend(differs(&p, &over(own, &c["shows"]), name));
            p.select(&[1]);
            bad.extend(differs(&p, own_map, &format!("{name}, then a plain element")));
            p.select(&[]);
            bad.extend(differs(&p, own_map, &format!("{name}, then nothing")));
        }
        for at in [&[0][..], &[]] {
            let mut p = P::open(own_map, doc_of(&[json!({})]));
            p.select(at);
            for f in ["cap", "join"] {
                for (v, label) in corpus["menu"][f].as_object().unwrap().iter().rev() {
                    p.choose(label.as_str().unwrap());
                    bad.extend(differs(&p, json!({f: v}).as_object().unwrap(), &format!("{label} chosen with {at:?} selected")));
                }
            }
        }
        for c in part("edits", 7) {
            let name = c["name"].as_str().unwrap();
            let mut p = P::open(own_map, doc_of(&[c["stroke"].clone()]));
            p.select(&[0]);
            p.commit(c["commit"][0].as_str().unwrap(), &c["commit"][1]);
            let s = strokes(&p, 0)[0].unwrap();
            let got = (json!(s.dash_array()), s.dash_align_anchors);
            let want: Vec<f64> = c["dash"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            if got != (json!(want), c["dash_align_anchors"].as_bool().unwrap()) {
                bad.push(format!("{name}: the element is dashed {got:?}, not {want:?}"));
            }
        }
        for c in part("typed", 10) {
            let name = c["name"].as_str().unwrap();
            let mut at = 0;
            let mut p = P::open(&over(own, &c["own"]), doc_of(c["strokes"].as_array().unwrap()));
            p.select(&[0]);
            for (i, step) in c["steps"].as_array().unwrap().iter().enumerate() {
                if let Some(n) = step["select"].as_u64() {
                    at = n as usize;
                    p.select(&[at]);
                    continue;
                }
                p.commit(step["commit"][0].as_str().unwrap(), &step["commit"][1]);
                let want: Vec<f64> = step["dash"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
                let got: Vec<_> = strokes(&p, at).iter().map(|s| s.unwrap().dash_array().to_vec()).collect();
                if got.iter().any(|g| *g != want) {
                    bad.push(format!("{name}, step {i}: the element is dashed {got:?}, not {want:?}"));
                }
                let lengths: Map<String, Value> = LENGTHS.iter().map(|f| f.to_string())
                    .zip(step["lengths"].as_array().unwrap().iter().cloned()).collect();
                bad.extend(differs(&p, &lengths, &format!("{name}, step {i}")));
            }
        }
        for c in part("mixed", 35) {
            let name = c["name"].as_str().unwrap();
            let specs = c["strokes"].as_array().unwrap();
            let mut elements: Vec<Element> = specs.iter().map(element_of).collect();
            let all: Vec<usize> = (0..elements.len()).collect();
            elements.extend(first().iter().map(element_of));
            let own = Value::Object(over(own, &c["own"]));
            let mut p = P::open(own.as_object().unwrap(), doc_with(elements));
            if c["no_default"] == true {
                p.set_default(None);
            } else if let Some(default) = c.get("default") {
                p.set_default(stroke_of(default));
            }
            p.select(&[all.len()]);
            p.select(&[all.len() + 1]);
            let order: Option<Vec<usize>> = c["order"].as_array()
                .map(|o| o.iter().map(|i| i.as_u64().unwrap() as usize).collect());
            p.select(order.as_ref().unwrap_or(&all));
            bad.extend(differs(&p, &over(&own, &c["shows"]), name));
            let every = |p: &P| -> Vec<Option<Stroke>> { all.iter().flat_map(|i| strokes(p, *i)).collect() };
            let was = every(&p);
            p.commit(c["commit"][0].as_str().unwrap(), &c["commit"][1]);
            let after = every(&p);
            let widths = json!(after.iter().map(|s| s.map(|s| s.width)).collect::<Vec<_>>());
            let got = json!([after.iter().map(|s| s.map(|s| s.dash_array().to_vec())).collect::<Vec<_>>(),
                             after.iter().map(|s| s.map(|s| s.dash_align_anchors)).collect::<Vec<_>>(),
                             if c["widths"].is_null() { Value::Null } else { widths }]);
            let want = json!([c["dashes"], c["anchors"], c["widths"]]);
            p.undo();
            if every(&p) != was {
                bad.push(format!("{name}: one undo does not give every stroke back"));
            }
            p.redo();
            if every(&p) != after {
                bad.push(format!("{name}: a redo does not give the edit back"));
            }
            if got != want {
                bad.push(format!("{name}: the strokes are dashed {got}, not {want}"));
            }
            p.select(&[]);
            bad.extend(differs(&p, &over(&own, &c["then"]), &format!("{name}, then nothing")));
            if c["no_default"] == true {
                continue; // the edit made the default of the stroke it built on
            }
            bad.extend(super::StrokePanelState::DASH_FIELDS.into_iter().filter_map(|f| {
                let (global, held) = (p.global(f)?, p.shown(f));
                (norm(&global) != norm(&held))
                    .then(|| format!("{name}: the global of {f} is {global}, the panel's own {held}"))
            }));
        }
        for c in part("defaults", 26) {
            let name = c["name"].as_str().unwrap();
            let mut elements: Vec<Element> = c["strokes"].as_array().unwrap().iter().map(element_of).collect();
            let count = elements.len();
            elements.extend(first().iter().map(element_of));
            let mut p = P::open(&over(own, &c["own"]), doc_with(elements));
            p.set_default(if c["default"].is_null() { None } else { stroke_of(&c["default"]) });
            if !c["elsewhere"].is_null() {
                p.set_elsewhere(stroke_of(&c["elsewhere"]));
            }
            let elsewhere = p.elsewhere();
            p.select(&[count]);
            p.select(&[count + 1]);
            p.select(&c["select"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect::<Vec<_>>());
            bad.extend(differs(&p, &over(&Value::Object(over(own, &c["own"])), &c["shows"]), name));
            let Some(after) = c["after"].as_array() else { continue };
            let every = |p: &P| -> Vec<Option<Stroke>> { (0..count).flat_map(|i| strokes(p, i)).collect() };
            let was = every(&p);
            let edited = match c["press"].as_str() {
                Some(widget) => {
                    p.press(widget);
                    vec!["start_arrowhead", "end_arrowhead"]
                }
                None => {
                    p.commit(c["commit"][0].as_str().unwrap(), &c["commit"][1]);
                    vec![c["commit"][0].as_str().unwrap()]
                }
            };
            let got = every(&p);
            let want: Vec<Option<Stroke>> = after.iter().map(stroke_of).collect();
            if got != want {
                bad.push(format!("{name}: the strokes are {got:?}, not {want:?}"));
            }
            if p.default() != stroke_of(&c["default_after"]) {
                bad.push(format!("{name}: the default is {:?}, not {}", p.default(), c["default_after"]));
            }
            if !c["elsewhere"].is_null() && p.elsewhere() != elsewhere {
                bad.push(format!("{name}: the other documents' default is {:?}, not {elsewhere:?}", p.elsewhere()));
            }
            let then = over(own, &c["then"]);
            bad.extend(differs(&p, &then, &format!("{name}, after it")));
            if got != was {
                p.undo();
                if every(&p) != was {
                    bad.push(format!("{name}: one undo does not give every stroke back"));
                }
                p.redo();
            }
            p.select(&[]);
            if !c["cleared"].is_null() {
                // The edit wrote nothing for the next line, so with nothing
                // selected the panel shows the default as it was.
                bad.extend(differs(&p, &over(own, &c["cleared"]), &format!("{name}, then nothing")));
                continue;
            }
            bad.extend(differs(&p, &then, &format!("{name}, then nothing")));
            bad.extend(edited.into_iter().filter_map(|f| {
                let global = p.global(f)?;
                (norm(&global) != norm(&then[f])).then(|| format!("{name}: the global of {f} is {global}, not {}", then[f]))
            }));
        }
        assert!(bad.is_empty(), "{} differences:\n{}", bad.len(), bad.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpreter::workspace::Workspace;
    use serde_json::{json, Value};
    use std::collections::HashMap;

    fn root() -> &'static str {
        concat!(env!("CARGO_MANIFEST_DIR"), "/..")
    }

    /// The bracketed list literal that follows `head` in the reference's
    /// `effects.py`, as its quoted strings. Refuses anything that is not a
    /// quoted string, so a reshaped literal reds here instead of reading short.
    fn reference_list(head: &str) -> Vec<String> {
        let src = std::fs::read_to_string(format!("{}/workspace_interpreter/effects.py", root()))
            .expect("effects.py is readable");
        assert_eq!(src.matches(head).count(), 1, "effects.py must define `{head}` once");
        let start = src.find(head).unwrap() + head.len();
        let body = &src[start..start + src[start..].find(']').unwrap()];
        let items: Vec<String> = body
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                assert!(s.len() > 2 && s.starts_with('"') && s.ends_with('"'),
                        "not a quoted string in `{head}`: {s:?}");
                s[1..s.len() - 1].to_string()
            })
            .collect();
        assert!(items.len() > 10, "`{head}` read {} items: {items:?}", items.len());
        items
    }

    /// **A11's key list is the reference's**, element for element and in its
    /// order. It is read here, never re-typed from a port.
    #[test]
    fn the_render_keys_are_the_references() {
        let want = reference_list("STROKE_RENDER_KEYS: list[str] = [");
        let got: Vec<String> = STROKE_RENDER_KEYS.iter().map(|k| k.to_string()).collect();
        assert_eq!(got, want);
        for k in &want {
            assert!(is_render_key(k), "{k} is a render key");
            assert!(StrokeEditGroup::from_field(k).is_some(), "{k} must own a group");
        }
        // The trigger is the GLOBAL write: a panel key, and a UI-only global,
        // are not render keys.
        for k in ["cap", "weight", "stroke_link_arrowhead_scale", "stroke_brush", ""] {
            assert!(!is_render_key(k), "{k:?} is not a render key");
        }
    }

    fn declared() -> HashMap<String, Value> {
        Workspace::load().expect("workspace loads").panel_state_defaults(STROKE_PANEL)
    }

    /// **The field list is the workspace's.** `from_store` reads every field
    /// the panel declares, and nothing else.
    #[test]
    fn the_fields_are_the_declared_panel_state() {
        let mut want: Vec<String> = declared().into_keys().collect();
        want.sort();
        let mut got: Vec<String> = StrokePanelState::FIELDS.iter().map(|k| k.to_string()).collect();
        got.sort();
        assert!(want.len() > 10, "the declared state was read: {want:?}");
        assert_eq!(got, want);
    }

    /// A value of `declared`'s type that differs from it.
    fn probe(declared: &Value) -> Value {
        match declared {
            Value::Bool(b) => json!(!b),
            Value::String(_) => json!("zz_probe"),
            Value::Number(_) | Value::Null => json!(777.0),
            other => panic!("no probe for {other}"),
        }
    }

    /// **The defaults are the declared ones, and every field is writable.**
    /// Writing a field's declared default into the default panel changes
    /// nothing; writing any other value changes it.
    #[test]
    fn the_default_panel_is_the_declared_one_and_set_field_knows_every_field() {
        let base = StrokePanelState::default();
        for (field, value) in declared() {
            let mut sp = base.clone();
            sp.set_field(&field, &value);
            assert_eq!(sp, base, "{field}: the declared default {value} is not the default");
            let mut sp = base.clone();
            sp.set_field(&field, &probe(&value));
            assert_ne!(sp, base, "{field}: set_field does not write it");
        }
    }

    fn store_with_panel(fields: &[(&str, Value)]) -> StateStore {
        let mut store = StateStore::new();
        store.init_panel(STROKE_PANEL,
                         fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect());
        store
    }

    /// **A blank pair ends the pattern** (`stroke_law.py`, `dash_array`: the
    /// loop over pairs 2 and 3 `break`s at the first pair with either half
    /// unset). So pair 3 counts only after a whole pair 2. Every presence
    /// combination, each slot a distinct value so a pair written into the
    /// wrong slot cannot pass.
    #[test]
    fn a_blank_dash_pair_ends_the_pattern_as_the_reference_does() {
        use crate::geometry::element::{Color, Stroke};
        let (d1, g1, d2, g2, d3, g3) = (1.0, 2.0, 3.0, 4.0, 5.0, 6.0);
        let cases: [(&str, Option<f64>, Option<f64>, Option<f64>, Option<f64>, &[f64]); 6] = [
            ("no optional pair", None, None, None, None, &[d1, g1]),
            ("pair 2 only", Some(d2), Some(g2), None, None, &[d1, g1, d2, g2]),
            ("both pairs", Some(d2), Some(g2), Some(d3), Some(g3), &[d1, g1, d2, g2, d3, g3]),
            ("pair 3 without pair 2", None, None, Some(d3), Some(g3), &[d1, g1]),
            ("pair 3 after half of pair 2", Some(d2), None, Some(d3), Some(g3), &[d1, g1]),
            ("half of pair 3", Some(d2), Some(g2), Some(d3), None, &[d1, g1, d2, g2]),
        ];
        let mut wrong = vec![];
        for (name, dash_2, gap_2, dash_3, gap_3, want) in cases {
            let sp = StrokePanelState {
                dashed: true, dash_1: d1, gap_1: g1, dash_2, gap_2, dash_3, gap_3,
                ..StrokePanelState::default()
            };
            let s = stroke_with_group(Stroke::new(Color::BLACK, 1.0), &sp, StrokeEditGroup::Dash, 1.0);
            if s.dash_array() != want {
                wrong.push(format!("{name}: {:?}, not {want:?}", s.dash_array()));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// **The reference's order: the panel scope, then the flat global, then
    /// the declared default** (`effects.py`, `stroke_panel_state`). A null
    /// counts as absent at each step.
    #[test]
    fn from_store_reads_the_panel_then_the_global_then_the_default() {
        let empty = StateStore::new();
        assert_eq!(StrokePanelState::from_store(&empty), StrokePanelState::default());

        let mut store = StateStore::new();
        store.set("stroke_cap", json!("round"));
        assert_eq!(StrokePanelState::from_store(&store).cap, "round", "the global is read");
        let mut store = store_with_panel(&[("cap", json!("square"))]);
        store.set("stroke_cap", json!("round"));
        assert_eq!(StrokePanelState::from_store(&store).cap, "square", "the panel wins");
        store.set_panel(STROKE_PANEL, "cap", Value::Null);
        assert_eq!(StrokePanelState::from_store(&store).cap, "round", "a null panel value is absent");

        // The asymmetric spellings: weight's global is `stroke_width`, and
        // `align_stroke` reads `stroke_align_stroke`, then `stroke_align`.
        let mut store = StateStore::new();
        store.set("stroke_width", json!(3.5));
        store.set("stroke_weight", json!(9.0));
        store.set("stroke_align", json!("inside"));
        let sp = StrokePanelState::from_store(&store);
        assert_eq!((sp.weight, sp.align.as_str()), (3.5, "inside"));
        store.set("stroke_align_stroke", json!("outside"));
        assert_eq!(StrokePanelState::from_store(&store).align, "outside");

        // An optional dash pair: a null global leaves it unused, a number sets it.
        let mut store = store_with_panel(&[("dash_2", Value::Null)]);
        store.set("stroke_dash_2", Value::Null);
        assert_eq!(StrokePanelState::from_store(&store).dash_2, None);
        store.set("stroke_dash_2", json!(4.0));
        assert_eq!(StrokePanelState::from_store(&store).dash_2, Some(4.0));
    }

    #[test]
    fn tspan_stroke_live_values_and_panel_apply() {
        use std::rc::Rc;
        use crate::document::document::{Document, ElementSelection};
        use crate::geometry::element::{Color, CommonProps, Element, Fill, LayerElem, TextElem};
        use crate::geometry::tspan::{Tspan, TspanStroke};

        let mut s_a = Stroke::new(Color::rgb(1.0, 0.0, 0.0), 6.0);
        s_a.linecap = LineCap::Round;
        let mut s_b = Stroke::new(Color::rgb(0.0, 0.0, 1.0), 6.0);
        s_b.linecap = LineCap::Butt;

        let txt = Element::Text(TextElem {
            x: 10.0, y: 20.0, width: 0.0, height: 0.0,
            font_size: 16.0, font_family: "Arial".into(),
            font_weight: "normal".into(), font_style: "normal".into(),
            text_anchor: String::new(),
            fill: Some(Fill::new(Color::BLACK)),
            stroke: Some(s_a),
            common: CommonProps::default(),
            line_height: String::new(), letter_spacing: String::new(),
            kerning: String::new(), text_decoration: String::new(),
            text_transform: String::new(), font_variant: String::new(),
            baseline_shift: String::new(), vertical_scale: String::new(),
            horizontal_scale: String::new(), rotate: String::new(),
            xml_lang: String::new(), aa_mode: String::new(),
            tspans: vec![
                Tspan { id: 0, content: "A".into(), ..Tspan::default_tspan() },
                Tspan { id: 1, content: "B".into(), stroke: Some(TspanStroke::Paint(s_b)), ..Tspan::default_tspan() },
            ],
        });
        let layer = Element::Layer(LayerElem {
            children: vec![Rc::new(txt)],
            isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("L".into()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        };
        let lv = live_values(&doc, &StrokePanelState::default(), None);
        assert_eq!(lv.get("weight"), Some(&json!(6.0)), "common width shown");
        assert_eq!(lv.get("cap"), Some(&json!("")), "differing cap shown empty");
        assert_eq!(lv.get("join"), Some(&json!("miter")), "common join shown");

        // Applying a cap change sets cap on both ranges while keeping their colours.
        let mut model = Model::new(doc, None);
        let mut sp = StrokePanelState::default();
        sp.cap = "square".into();
        apply_stroke_panel_to_selection(&mut model, &sp, "cap");
        let Element::Text(after) = model.document().get_element(&vec![0, 0]).unwrap() else { panic!() };
        assert_eq!(after.stroke.unwrap().linecap, LineCap::Square);
        let Some(TspanStroke::Paint(sb_after)) = after.tspans[1].stroke else { panic!() };
        assert_eq!(sb_after.linecap, LineCap::Square);
        assert_eq!(sb_after.color, Color::rgb(0.0, 0.0, 1.0));
        let lv2 = live_values(model.document(), &StrokePanelState::default(), None);
        assert_eq!(lv2.get("cap"), Some(&json!("square")), "now both ranges agree on square cap");
    }
}
