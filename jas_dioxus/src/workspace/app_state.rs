//! Application state types extracted from `app.rs`.
//!
//! Contains `TabState`, `AppState`, and the `Act` / `AppHandle` type aliases.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};
use wasm_bindgen::JsCast;

use crate::canvas::render;
use crate::document::controller::Controller;
use crate::document::model::Model;
use crate::geometry::element::{Color, Fill, Stroke};
use crate::tools::type_tool::TypeTool;
use crate::tools::type_on_path_tool::TypeOnPathTool;
use crate::tools::tool::{CanvasTool, ToolKind};
use crate::tools::yaml_tool::YamlTool;
// The Stroke panel law moved to `interpreter::stroke_host` (FB wave 2b, W2b-4),
// where the engine calls it too. Re-exported so the web paths are unchanged.
pub(crate) use crate::interpreter::stroke_host::StrokePanelState;
use crate::interpreter::stroke_host::StrokeEditGroup;

// W2b-6: the Character panel's field-scoped apply law now lives in an
// UNGATED host so the engine can call it (`interpreter/character_host.rs`).
// It MOVED; it was not copied. These re-exports keep every existing call
// site in this module and in `renderer.rs` spelled exactly as it was, which
// is what makes the move reviewable as a move.
// Only the names this module and its neighbours actually spell: the six the
// compiler reported as unused (the three field enums, `case_flags`,
// `baseline_shift_state`, `kerning_attr`) are internal to the law and are
// imported from the host directly by anything that needs them later.
pub(crate) use crate::interpreter::character_host::{
    CharacterAttrs,
    CharacterEditGroup,
    CharacterPanelState,
    character_attrs_of,
    character_with_group,
    cp_with_element_siblings,
};
pub(crate) use crate::interpreter::character_host::{
    character_attrs_for, set_character_attrs,
};
pub(crate) use crate::interpreter::character_host::{
    fmt_num, is_known_baseline_shift, parse_style_name, text_decoration_flags,
    text_decoration_from_flags, text_decoration_with_flags,
};

// W2b-7: the Paragraph apply law lives in the ungated `paragraph_host` so the
// engine can call it. Re-exported here under its old spellings so not one web
// call site moved — a half-lifted host is worse than none, it is a SECOND COPY
// of the rules.
pub(crate) use crate::interpreter::paragraph_host::{
    ParagraphPanelState,
    apply_align_radio,
    ensure_paragraph_wrapper,
    paragraph_align_attrs,
};


/// Build a YAML-driven canvas tool from the embedded workspace's
/// `tools.<id>` spec. Shared by every migrated tool — each one is a
/// one-line `yaml_tool("rect")`-style construction in `with_model`.
///
/// All three expect() failures would indicate a build-time invariant
/// violation (workspace.json missing, corrupted, or schema-drifted
/// from the corresponding YAML source). workspace.json is embedded
/// via `include_str!`, so these paths don't cover runtime-file-IO
/// failures.
fn yaml_tool(id: &str) -> Box<dyn CanvasTool> {
    use crate::interpreter::workspace::Workspace;
    let ws = Workspace::load()
        .expect("embedded workspace.json must parse");
    let spec = ws
        .data()
        .get("tools")
        .and_then(|t| t.get(id))
        .unwrap_or_else(|| panic!("workspace.json must declare a '{id}' tool"));
    let tool = YamlTool::from_workspace_tool(spec)
        .unwrap_or_else(|| panic!("tool '{id}' spec must parse into ToolSpec"));
    Box::new(tool)
}

/// Shared application state handle, available via `use_context::<AppHandle>()`.
pub(crate) type AppHandle = Rc<RefCell<AppState>>;

/// Universal state mutation handle, available via `use_context::<Act>()`.
/// Call `(act.0.borrow_mut())(Box::new(|st| { ... }))` to mutate AppState.
#[derive(Clone)]
pub(crate) struct Act(pub Rc<RefCell<dyn FnMut(Box<dyn FnOnce(&mut AppState)>)>>);

// ---------------------------------------------------------------------------

/// Re-export of [`crate::document::model::EditingTarget`] — this
/// lived on ``TabState`` before the editing-target / mask-isolation
/// state moved to ``Model`` for parity with Swift / OCaml / Python
/// and to give drawing tools access via ``&mut Model``. Kept as an
/// alias so existing callers continue to see
/// ``crate::workspace::app_state::EditingTarget``.
pub(crate) use crate::document::model::EditingTarget;

/// The panel selections that name objects of ONE document: the Layers panel's
/// rows (element paths) and the Artboards panel's rows (artboard ids) with
/// their shift-click anchor. Each tab holds its own (`TabState::panel_selections`),
/// read through `AppState::layers_panel_selection`, `artboards_panel_selection`
/// and `artboards_panel_anchor` and written through
/// `AppState::panel_selections_mut`, so a selection made in one tab never acts
/// in another: the Mac keeps them in the document's model store
/// (`layersPanelSelection(model:)`, PanelMenu.swift) and the engine in its one
/// document session. Artboard ids are the document's own and a file carries
/// them (`document_to_svg`'s `inkscape:page id`), so two tabs can hold equal ids.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TabPanelSelections {
    /// The Layers panel's selected rows. Independent of element selection
    /// (the select square). Used for menu operations and drag.
    pub(crate) layers: Vec<Vec<usize>>,
    /// The Artboards panel's selected artboard ids, tracked by stable id so
    /// the selection survives a reorder (ARTBOARDS.md §Selection semantics).
    pub(crate) artboards: Vec<String>,
    /// The anchor id for a shift-click range in the Artboards panel.
    pub(crate) artboards_anchor: Option<String>,
}

/// The panel display state that names rows of ONE document: the Layers
/// twirl's closed containers, the selection the Layers reveal last ran for,
/// the Layers row being renamed with what its input holds, the open Layers row
/// menu, the Layers solo (its soloed row and the visibilities it saved), and
/// the artboard being renamed. Each tab holds its own (`TabState::panel_view`),
/// read through `AppState::layers_collapsed_paths`, `layers_renaming`,
/// `layers_context_menu`, `layers_solo_path`, `layers_solo_saved` and
/// `artboards_renaming` and written through `AppState::panel_view_mut`, so a
/// twirl, a rename, a row menu or a solo made in one tab never shows or acts
/// in another (a solo restored in another tab wrote the saved visibilities onto
/// that document's rows): the Mac keeps the twirls and the rename in the
/// document's model store (`layersCollapsedPaths(model:)`,
/// `layersRenamingPath(model:)`, PanelMenu.swift) and reveals on a selection
/// change per Model, and the engine keeps them in its one document session. The
/// Layers drag pair is not here: it is the pointer's gesture state, and the app
/// has one pointer.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TabPanelView {
    /// Collapsed element paths in the layers panel. Elements not in this
    /// set are expanded (open) by default.
    pub(crate) layers_collapsed: std::collections::HashSet<Vec<usize>>,
    /// The canvas selection the Layers reveal last ran for (row 78): the
    /// reveal runs when the selection CHANGES, never on every render, so a
    /// container holding the selection can be collapsed and stays collapsed.
    /// `None` until the document's first render. Swift runs the same law from
    /// its Model's document setter; moving this one out of the render too is
    /// row 78 step 3.
    pub(crate) layers_reveal_seen: Option<Vec<Vec<usize>>>,
    /// Element path currently being renamed in the layers panel, or None.
    pub(crate) layers_renaming: Option<Vec<usize>>,
    /// What the rename input holds since the user last typed (its `oninput`),
    /// or None when nothing was typed; `commit_layer_rename` takes it.
    pub(crate) layers_rename_draft: Option<String>,
    /// Context menu state: (screen_x, screen_y, right-clicked element path).
    pub(crate) layers_context_menu: Option<(f64, f64, Vec<usize>)>,
    /// Id of the artboard currently being renamed inline, or None.
    pub(crate) artboards_renaming: Option<String>,
    /// The Layers solo's soloed row (`panel.solo_path`), as the YAML wrote it;
    /// None reads as null. An eye's second Option-click on it restores
    /// `layers_solo_saved` (actions.yaml `solo_element_visibility`).
    pub(crate) layers_solo_path: Option<serde_json::Value>,
    /// The Layers solo's saved [path, visibility] pairs (`panel.solo_saved`),
    /// as the YAML wrote them; None reads as `[]`.
    pub(crate) layers_solo_saved: Option<serde_json::Value>,
}

/// Per-tab state: each tab has its own document and tools.
/// View state (zoom_level, view_offset_x, view_offset_y) lives on the
/// inner Model so doc.zoom.* effects can mutate it directly.
///
/// **There is no internal clipboard here, and its absence is a ruling.** This
/// struct used to carry `clipboard: Vec<Element>`, a Rust-only buffer written by
/// all five copy sites and read by exactly one place — the fallback in
/// `workspace::clipboard::clipboard_read_and_paste`. That fallback made a paste
/// of non-SVG text, or of an empty clipboard, produce STALE INTERNAL ARTWORK
/// instead of what the system clipboard held (LAYER_STRUCTURE.md §8.3, D4/D5).
/// JYH ruled 2026-07-28 that Swift — which never had such a buffer — is canon.
/// Deleting the reader left the field write-only, so the field went too. Copy
/// now writes the system clipboard and nothing else, in both ports.
pub(crate) struct TabState {
    /// Stable per-tab identity (monotonic within a process) so a batch owner
    /// can restore `model.batch_action_name` on the exact tab it set it on
    /// even if effects add, remove, or switch tabs (row 415).
    pub(crate) id: usize,
    pub(crate) model: Model,
    pub(crate) tools: HashMap<ToolKind, Box<dyn CanvasTool>>,
    /// The SVG this document was last opened from or saved as — "the saved
    /// version", for Revert.
    ///
    /// JasSwift's revert re-reads the file FROM DISK BY PATH. A browser has no
    /// path to re-read, so the saved bytes are retained here instead and
    /// re-parsed on revert. JYH ruled this the reasonable path at council
    /// 2026-07-30, over rewinding the journal: it mirrors Swift's round-trip
    /// exactly, SVG lossiness included, which is what the prime directive asks
    /// for. The cost is heap — roughly a second copy of the document while the
    /// tab is open — and NOT browser storage quota, which it would only touch
    /// if session persistence retained it too.
    ///
    /// `None` means never opened and never saved, which is Revert's own guard:
    /// there is no saved version to return to. Same condition JasSwift spells
    /// as `model.hasFilename`.
    pub(crate) saved_svg: Option<String>,
    /// Per-document values for the `workspace/state.yaml` keys with no typed
    /// slot on `AppState` (a tool's options, written by its dialog's OK), per
    /// document as the Mac's model store keeps them, read over the declared
    /// defaults by the live state map, the tool bridge, and the action scope.
    pub(crate) state: serde_json::Map<String, serde_json::Value>,
    /// This document's Layers and Artboards panel selections ([`TabPanelSelections`]).
    pub(crate) panel_selections: TabPanelSelections,
    /// This document's Layers and Artboards panel display state ([`TabPanelView`]).
    pub(crate) panel_view: TabPanelView,
}

impl TabState {
    pub(crate) fn new() -> Self {
        Self::with_model(Model::default())
    }

    pub(crate) fn with_model(model: Model) -> Self {
        Self::with_model_and_saved(model, None)
    }

    /// As [`with_model`], recording the SVG the document came from — the
    /// baseline Revert returns to. `open_file_dialog` supplies it.
    pub(crate) fn with_model_and_saved(model: Model, saved_svg: Option<String>) -> Self {
        let mut tools: HashMap<ToolKind, Box<dyn CanvasTool>> = HashMap::new();
        tools.insert(ToolKind::Selection, yaml_tool("selection"));
        tools.insert(ToolKind::PartialSelection, yaml_tool("partial_selection"));
        tools.insert(ToolKind::InteriorSelection, yaml_tool("interior_selection"));
        tools.insert(ToolKind::MagicWand, yaml_tool("magic_wand"));
        // Transform tools (selection-aware, like MagicWand). Without these the
        // active_tool resolves to Scale/Rotate/Shear but tab.tools.get returns
        // None, so the tool draws no overlay and dispatches no gesture — i.e.
        // selecting Scale/Rotate/Shear did nothing.
        tools.insert(ToolKind::Scale, yaml_tool("scale"));
        tools.insert(ToolKind::Rotate, yaml_tool("rotate"));
        tools.insert(ToolKind::Shear, yaml_tool("shear"));
        tools.insert(ToolKind::Pen, yaml_tool("pen"));
        tools.insert(ToolKind::AddAnchorPoint, yaml_tool("add_anchor_point"));
        tools.insert(ToolKind::DeleteAnchorPoint, yaml_tool("delete_anchor_point"));
        tools.insert(ToolKind::AnchorPoint, yaml_tool("anchor_point"));
        tools.insert(ToolKind::Pencil, yaml_tool("pencil"));
        tools.insert(ToolKind::Paintbrush, yaml_tool("paintbrush"));
        tools.insert(ToolKind::BlobBrush, yaml_tool("blob_brush"));
        tools.insert(ToolKind::PathEraser, yaml_tool("path_eraser"));
        tools.insert(ToolKind::Smooth, yaml_tool("smooth"));
        tools.insert(ToolKind::Type, Box::new(TypeTool::new()));
        tools.insert(ToolKind::TypeOnPath, Box::new(TypeOnPathTool::new()));
        tools.insert(ToolKind::Rect, yaml_tool("rect"));
        tools.insert(ToolKind::RoundedRect, yaml_tool("rounded_rect"));
        tools.insert(ToolKind::Ellipse, yaml_tool("ellipse"));
        tools.insert(ToolKind::Polygon, yaml_tool("polygon"));
        tools.insert(ToolKind::Star, yaml_tool("star"));
        tools.insert(ToolKind::Line, yaml_tool("line"));
        tools.insert(ToolKind::Lasso, yaml_tool("lasso"));
        tools.insert(ToolKind::Hand, yaml_tool("hand"));
        tools.insert(ToolKind::Zoom, yaml_tool("zoom"));
        tools.insert(ToolKind::Eyedropper, yaml_tool("eyedropper"));
        tools.insert(ToolKind::Artboard, yaml_tool("artboard"));
        tools.insert(ToolKind::Gradient, yaml_tool("gradient"));
        let mut model = model;
        // Initial centering at construction time uses Model's default
        // viewport (888x900 from layout.yaml). The first call to
        // AppState::sync_viewport_dimensions re-runs centering with
        // the actual canvas size. Per ZOOM_TOOL.md §Document-open
        // behavior.
        //
        // Empty panel selection, and that is the CORRECT answer rather than a
        // stand-in: a tab being constructed has no Artboards-panel selection
        // yet, so `current_artboard` is the first board by its own rule.
        model.center_view_on_current_artboard(&[]);
        static NEXT_TAB_ID: std::sync::atomic::AtomicUsize =
            std::sync::atomic::AtomicUsize::new(1);
        let id = NEXT_TAB_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            id,
            model,
            tools,
            saved_svg,
            state: serde_json::Map::new(),
            panel_selections: TabPanelSelections::default(),
            panel_view: TabPanelView::default(),
        }
    }
}

/// Shared application state.
pub(crate) struct AppState {
    pub(crate) tabs: Vec<TabState>,
    pub(crate) active_tab: usize,
    pub(crate) active_tool: ToolKind,
    /// Tool to restore when the spacebar pass-through to Hand
    /// releases. None when no Space-held pass-through is active. Per
    /// HAND_TOOL.md §Spacebar pass-through.
    pub(crate) prior_tool_for_spacebar: Option<ToolKind>,
    pub(crate) app_config: super::workspace::AppConfig,
    pub(crate) workspace_layout: super::workspace::WorkspaceLayout,
    /// Which fill/stroke square is on top (active). true = fill, false = stroke.
    pub(crate) fill_on_top: bool,
    /// Color panel mode (panel-local, not persisted).
    pub(crate) color_panel_mode: super::color_panel_view::ColorMode,
    /// App-level default fill (used when no document is open).
    pub(crate) app_default_fill: Option<Fill>,
    /// App-level default stroke (used when no document is open).
    pub(crate) app_default_stroke: Option<Stroke>,
    /// Mutable swatch libraries (initialized from workspace data).
    pub(crate) swatch_libraries: serde_json::Value,
    /// Mutable brush libraries (initialized from workspace data).
    /// Keyed by library slug. Mutated by the brush.* and data.*
    /// effect handlers. See `transcripts/BRUSHES.md`.
    pub(crate) brush_libraries: serde_json::Value,
    /// Mutable gradient libraries, app-global like the swatch libraries
    /// (design 2026-11-17 §1): seeded from the bundle, keyed by id.
    pub(crate) gradient_libraries: serde_json::Value,
    /// Host file writes the interpreter queued (`brush.save_library`'s
    /// `{kind, slug, manifest}`), drained by `renderer::drain_pending_writes`
    /// after each dispatch: a browser download on the web.
    pub(crate) pending_writes: Vec<serde_json::Value>,
    /// The declared menu item an `open_menu` effect asked the host to pop up
    /// (the Brushes toolbar's library button), taken by the panel menu view.
    pub(crate) pending_menu: Option<String>,
    /// Stroke panel state — mirrored to/from global state for selection sync.
    pub(crate) stroke_panel: StrokePanelState,
    /// Gradient panel state — mirrored to/from the active fill or stroke
    /// gradient on the selection. See `transcripts/GRADIENT.md`.
    pub(crate) gradient_panel: GradientPanelState,
    /// Character panel state — panel-local; pushed to selected Text /
    /// TextPath via apply_character_panel_to_selection.
    pub(crate) character_panel: CharacterPanelState,
    /// Paragraph panel state — panel-local; pushed to paragraph wrapper
    /// tspan(s) of selected Text / TextPath via
    /// `apply_paragraph_panel_to_selection`.
    pub(crate) paragraph_panel: ParagraphPanelState,
    /// Align panel state — mirrors state.align_* and drives the
    /// selection / artboard / key-object Align To mode. See
    /// transcripts/ALIGN.md §Panel state.
    pub(crate) align_panel: AlignPanelState,
    /// Boolean panel document-level options — mirrors
    /// state.boolean_* and is edited by the Boolean Options dialog.
    /// Read by `Controller::apply_destructive_boolean` and compound
    /// shape evaluation. See BOOLEAN.md §Boolean Options dialog.
    pub(crate) boolean_panel: BooleanPanelState,
    /// Opacity panel state — mirrors state in `workspace/panels/opacity.yaml`.
    /// `mode` and `opacity` are working values; `new_masks_*` are document
    /// preferences. See transcripts/OPACITY.md.
    pub(crate) opacity_panel: OpacityPanelState,
    /// Swatches panel state — mirrors state in
    /// `workspace/panels/swatches.yaml`. The select effect writes
    /// `selected_library` and `selected_swatches`; the panel uses
    /// `panel.selected_swatches.contains(swatch._index)` for the
    /// selection-highlight binding.
    pub(crate) swatches_panel: SwatchesPanelState,
    /// Active drag in the layers panel: the row the pointer is over and where
    /// the dragged rows would land. None while a press has not left its row,
    /// so a click never drops.
    pub(crate) layers_drag_target: Option<(Vec<usize>, crate::document::layers_drop::Landing)>,
    /// Row the layers-panel press started on (set on mousedown).
    pub(crate) layers_drag_source: Option<Vec<usize>>,
    /// Layers panel search query (case-insensitive name filter).
    pub(crate) layers_search_query: String,
    /// Isolation mode stack. Each entry is the path of a container that
    /// has been entered. Panel and canvas restrict interaction to
    /// descendants of the deepest (last) isolated container.
    /// Set of element types currently hidden by the layers type filter.
    /// Type names: layer, group, path, rect, circle, ellipse, polyline,
    /// polygon, text, textpath, line. When empty (default), all types
    /// are shown. When non-empty, matching element types are hidden.
    /// The CHECKED element types for the Layers filter -- `panel.type_filter`
    /// in layers.yaml, whose declared default is `[]`.
    ///
    /// Renamed from `layers_hidden_types` at council Q3.2: JYH ruled the filter
    /// in CHECKED semantics, so this holds what the artist ticked, not what is
    /// suppressed. EMPTY MEANS EVERYTHING SHOWN, which is both the declared
    /// default and the ruling's single exception -- see
    /// `algorithms::layers_filter::hidden_from_checked`, which is where the
    /// complement is taken and the only place that knows the difference.
    pub(crate) layers_type_filter: std::collections::HashSet<String>,
    /// Whether the type filter dropdown is open.
    pub(crate) layers_filter_dropdown_open: bool,

    /// Reference-point widget preference. One of the 9 anchor names.
    /// Persists as a panel preference, not per document.
    pub(crate) artboards_reference_point: String,
    /// Blue-dot accent flag on REARRANGE_BUTTON. True after the first
    /// list change in a session; phase-1 has no clear path (Rearrange
    /// Dialogue deferred).
    pub(crate) artboards_rearrange_dirty: bool,

    /// Symbols panel — id of the panel-selected master, or None. Keys on
    /// the stable master id so the selection survives instance placement /
    /// deletion. The target of Place Instance and Delete Symbol
    /// (SYMBOLS.md §8).
    pub(crate) symbols_selected: Option<String>,
    /// Properties panel constrain-proportions lock (decision-5 Part B
    /// polish). When true, a W/H edit scales the object uniformly. The
    /// prop_* values are computed from the selection, but this is a sticky
    /// user toggle, so it lives on AppState rather than a panel store.
    pub(crate) properties_constrain: bool,
    /// Id of the panel-selected concept in the Concepts panel, or None.
    /// The target of Place Instance (CONCEPTS.md §6).
    pub(crate) concepts_selected: Option<String>,
    /// GENERIC per-panel state, keyed by panel CONTENT id, holding the keys a
    /// panel declares in its YAML `state:` block that this app keeps no typed
    /// slot for.
    ///
    /// This is the reference interpreter's `StateStore` panel scope
    /// (`init_panel` / `set_panel`) and JasSwift's shared panel store, in this
    /// app: a scope is seeded lazily from `loader.panel_state_defaults` the
    /// first time a `set_panel_state` names its panel, and thereafter holds
    /// exactly the keys that have been written. Read back by
    /// `panels::panel_menu::panel_menu_ctx` (so a panel menu's `checked_when`
    /// evaluates the user's choice rather than the declared default) and by
    /// the dock's panel-body render.
    ///
    /// The fourteen panels this app keeps in TYPED slots
    /// (`stroke_panel`, `color_panel_mode`, `align_panel`, ...) are unaffected:
    /// a write whose (panel, key) names one of those is routed there instead,
    /// so every declared key has exactly one home. See
    /// `panels::panel_menu::typed_panel_slot_keys`.
    pub(crate) panel_state:
        std::collections::HashMap<String, serde_json::Map<String, serde_json::Value>>,
    /// The panel whose menu is running an action, set by
    /// `panel_menu::dispatch_yaml_menu` for the length of the dispatch. A
    /// `list_toggle` whose target is `panel.<key>` writes this panel, as the
    /// reference and the engine write their ACTIVE panel.
    pub(crate) menu_panel: Option<String>,
}

// The two recolour rules live web-free in `interpreter::colour_host`, where the
// engine's active-colour write also reads them; re-exported for the web paths.
pub(crate) use crate::interpreter::colour_host::{recolor_fill, recolor_stroke};

/// Gradient panel state fields — mirror the panel-local state declared
/// in `workspace/panels/gradient.yaml`. Populated by
/// `sync_gradient_panel_from_selection` when the selection changes;
/// pushed back to the active gradient on the selection by Phase 5
/// (panel writes). See `transcripts/GRADIENT.md` §Document model.
#[derive(Debug, Clone)]
pub(crate) struct GradientPanelState {
    /// "linear", "radial", or "freeform".
    pub gtype: String,
    /// −180..+180 degrees.
    pub angle: f64,
    /// 1–1000 percentage.
    pub aspect_ratio: f64,
    /// "classic", "smooth", "points", "lines".
    pub method: String,
    pub dither: bool,
    /// "within", "along", "across".
    pub stroke_sub_mode: String,
    /// Working stops list (color hex string + per-stop fields).
    pub stops: Vec<crate::geometry::element::GradientStop>,
    /// Index of the selected stop, or `-1` when nothing is selected.
    pub selected_stop_index: i64,
    /// Index of the selected midpoint, or `-1` when nothing is selected.
    pub selected_midpoint_index: i64,
    /// The eyedropper button's one-shot pick is armed (row 198;
    /// `gradient_host::PICKING_KEY`): the canvas's next press samples.
    pub picking: bool,
    /// Active library id (filename stem under workspace/gradients/).
    pub active_library_id: String,
    /// "small", "medium", or "large".
    pub thumbnail_size: String,
    /// True when the active attribute is solid/none and the panel is
    /// showing a seeded default — first edit promotes the attribute
    /// to a gradient.
    pub preview_state: bool,
    /// The slider's press snapshot (WIDGET_EVENTS.md §The stops kind), or
    /// null when no stop or midpoint is held.
    pub press: serde_json::Value,
    /// The whole gradient that a library's tile set last (`gradient_host::VALUE_KEY`).
    pub value: serde_json::Value,
}

impl GradientPanelState {
    /// Show `g`: its fields and its stops, with a selected stop that it has.
    pub(crate) fn show(&mut self, g: &crate::geometry::element::Gradient) {
        use crate::geometry::element::{GradientMethod, GradientType, StrokeSubMode};
        self.gtype = match g.gtype {
            GradientType::Linear => "linear",
            GradientType::Radial => "radial",
            GradientType::Freeform => "freeform",
        }.into();
        self.angle = g.angle;
        self.aspect_ratio = g.aspect_ratio;
        self.method = match g.method {
            GradientMethod::Classic => "classic",
            GradientMethod::Smooth => "smooth",
            GradientMethod::Points => "points",
            GradientMethod::Lines => "lines",
        }.into();
        self.dither = g.dither;
        self.stroke_sub_mode = match g.stroke_sub_mode {
            StrokeSubMode::Within => "within",
            StrokeSubMode::Along => "along",
            StrokeSubMode::Across => "across",
        }.into();
        self.stops = g.stops.clone();
        self.selected_stop_index = self.selected_stop_index.min(self.stops.len() as i64 - 1);
    }
}

impl Default for GradientPanelState {
    fn default() -> Self {
        use crate::geometry::element::{Color, GradientStop};
        Self {
            gtype: "linear".into(),
            angle: 0.0,
            aspect_ratio: 100.0,
            method: "classic".into(),
            dither: false,
            stroke_sub_mode: "within".into(),
            stops: vec![
                GradientStop {
                    color: Color::BLACK, opacity: 100.0,
                    location: 0.0, midpoint_to_next: 50.0,
                },
                GradientStop {
                    color: Color::WHITE, opacity: 100.0,
                    location: 100.0, midpoint_to_next: 50.0,
                },
            ],
            selected_stop_index: 0,
            selected_midpoint_index: -1,
            picking: false,
            active_library_id: "neutrals".into(),
            thumbnail_size: "large".into(),
            preview_state: false,
            press: serde_json::Value::Null,
            value: serde_json::Value::Null,
        }
    }
}
















/// Paragraph panel state fields — mirror the panel-local state
/// declared in `workspace/panels/paragraph.yaml`. Written to by the
/// renderer when the user edits a Paragraph panel control; read by
/// `apply_paragraph_panel_to_selection` to push the attributes onto
/// the paragraph wrapper tspan(s) inside the selected Text /
/// TextPath element. Phase 4.
/// Align panel state — mirrors the four fields documented in
/// `transcripts/ALIGN.md` §Panel state:
/// - `align_to`: selection target mode.
/// - `distribute_spacing`: explicit gap in points for Distribute
///   Spacing operations in key-object mode.
/// - `use_preview_bounds`: whether operations consult preview
///   (stroke-inclusive) bounds instead of geometric bounds.
/// The designated key object is NOT here: it names an element of ONE document,
/// so it lives on that tab's model (`AppState::align_key`).
#[derive(Debug, Clone)]
pub(crate) struct AlignPanelState {
    pub align_to: AlignTo,
    pub distribute_spacing: f64,
    pub use_preview_bounds: bool,
}

/// Align-To target mode. Defined beside the web-free align host, which the
/// native engine shares; re-exported here for the web panel state.
pub(crate) use crate::interpreter::align_host::AlignTo;

impl Default for AlignPanelState {
    fn default() -> Self {
        Self {
            align_to: AlignTo::Selection,
            distribute_spacing: 0.0,
            use_preview_bounds: false,
        }
    }
}

/// Mirror of the Boolean panel's document-level state per BOOLEAN.md
/// §Boolean Options dialog and §Repeat state. Edited by the Boolean
/// Options dialog and by every destructive / compound-creating
/// action; read by `Controller::apply_destructive_boolean`, compound
/// shape evaluation, and `Repeat Boolean Operation`.
#[derive(Debug, Clone)]
pub(crate) struct BooleanPanelState {
    /// Geometric tolerance in points. Default 0.0283 pt = 0.01 mm.
    pub precision: f64,
    /// When true, collinear points in boolean-op output within
    /// Precision are collapsed.
    pub remove_redundant_points: bool,
    /// When true, DIVIDE fragments with no fill and no stroke are
    /// discarded rather than kept as invisible paths.
    pub divide_remove_unpainted: bool,
    /// When true, Controller::simplify_selection runs on the boolean
    /// op's output as a post-step. Same algorithm as the standalone
    /// Object → Simplify command, just auto-applied. Off by default
    /// — refitting is lossy.
    pub apply_simplify_after_op: bool,
    /// Max-error tolerance (points) for Schneider curve fit. Used by
    /// both the post-op auto-simplify and the standalone Object →
    /// Simplify command. Default 0.5 pt.
    pub simplify_precision: f64,
    /// Most-recent op (one of 13 values plus None). See BOOLEAN.md
    /// §Repeat state. Populated by every destructive op and every
    /// compound-creating variant; consumed by Repeat Boolean
    /// Operation. Make / Release / Expand Compound Shape do not
    /// write this field.
    pub last_op: Option<String>,
}

impl Default for BooleanPanelState {
    fn default() -> Self {
        Self {
            precision: 0.0283,
            remove_redundant_points: false,
            divide_remove_unpainted: false,
            apply_simplify_after_op: false,
            simplify_precision: 0.5,
            last_op: None,
        }
    }
}

/// Opacity panel state fields — mirror the panel-local state declared in
/// `workspace/panels/opacity.yaml`. `blend_mode` and `opacity` are working
/// values shown in the panel controls; later phases synchronize them with
/// the selection's `element.mode` / `element.opacity`. The `new_masks_*`
/// fields are document-scoped preferences (Phase 1 stores them on the panel
/// state until the document model grows per-document preferences).
///
/// Named `blend_mode` rather than `mode` to avoid a collision with the Color
/// panel's `mode` key in the shared live-overrides map.
#[derive(Debug, Clone)]
pub(crate) struct OpacityPanelState {
    /// Working blend mode.
    pub blend_mode: super::super::geometry::element::BlendMode,
    /// Working opacity (0-100). Panel range is percent, distinct from the
    /// model's 0.0-1.0 fraction; later phases convert at the binding edge.
    pub opacity: f64,
    /// Panel-local: preview row collapsed when true.
    pub thumbnails_hidden: bool,
    /// Panel-local: isolated_blending / knockout_group toggles revealed
    /// inline when true.
    pub options_shown: bool,
    /// Document preference: initial `mask.clip` for newly made masks.
    pub new_masks_clipping: bool,
    /// Document preference: initial `mask.invert` for newly made masks.
    pub new_masks_inverted: bool,
}

impl Default for OpacityPanelState {
    fn default() -> Self {
        Self {
            blend_mode: super::super::geometry::element::BlendMode::Normal,
            opacity: 100.0,
            thumbnails_hidden: false,
            options_shown: false,
            new_masks_clipping: true,
            new_masks_inverted: false,
        }
    }
}

/// Swatches panel state. Tracks which library is the active scope
/// for selection (`selected_library`), the indices of selected
/// swatches within that library (`selected_swatches`), the list of
/// open libraries with their collapsed state, and the panel-local
/// thumbnail size. See `workspace/panels/swatches.yaml`.
#[derive(Debug, Clone)]
pub(crate) struct SwatchesPanelState {
    pub thumbnail_size: String,
    pub selected_library: String,
    pub selected_swatches: Vec<i64>,
    /// Each entry is { id: String, collapsed: bool }; serialized as
    /// JSON to keep the renderer's `foreach` over `panel.open_libraries`
    /// natural. We round-trip through serde_json::Value to avoid
    /// repeating that shape in three more types.
    pub open_libraries: serde_json::Value,
}

impl Default for SwatchesPanelState {
    fn default() -> Self {
        Self {
            thumbnail_size: "small".into(),
            selected_library: "web_colors".into(),
            selected_swatches: Vec::new(),
            open_libraries: serde_json::json!([
                {"id": "web_colors", "collapsed": false}
            ]),
        }
    }
}


impl AppState {
    /// The Artboards panel's facts a canvas tool reads (its selection and
    /// shift-click anchor), handed to the active tool before every pointer
    /// event and every claimed key (`CanvasTool::set_document_facts`): the
    /// tool runs on its own store, which holds neither (ARTBOARD_TOOL.md
    /// §Mousedown disambiguation order). The engine's routes hand the same
    /// keys (`JasEngine::artboard_facts`).
    pub(crate) fn artboard_tool_facts(&self) -> serde_json::Value {
        serde_json::json!({
            "artboards_panel_selection_ids": self.artboards_panel_selection(),
            "artboards_panel_anchor": self.artboards_panel_anchor(),
        })
    }

    pub(crate) fn new() -> Self {
        Self::with_session(super::session::load_session())
    }

    /// The app started with `session`, the documents that were open when it was
    /// last left (the place of the one in front, and each one's name and
    /// document), or None.
    fn with_session(session: Option<(usize, Vec<(String, crate::document::document::Document)>)>) -> Self {
        Self::load_preference_overrides();
        let app_config = Self::load_app_config();
        let workspace_layout = Self::load_or_migrate_workspace(&app_config);
        // Hydrate runtime BooleanPanelState from the persisted layout
        // copy. The reverse direction (writes flow back into
        // workspace_layout.boolean_options) happens in
        // set_app_state_field below.
        let boolean_panel = {
            let saved = &workspace_layout.boolean_options;
            BooleanPanelState {
                precision: saved.precision,
                remove_redundant_points: saved.remove_redundant_points,
                divide_remove_unpainted: saved.divide_remove_unpainted,
                apply_simplify_after_op: saved.apply_simplify_after_op,
                simplify_precision: saved.simplify_precision,
                last_op: None,
            }
        };
        // Restore tabs from previous session, if any.
        let (tabs, active_tab) =
            if let Some((saved_active, restored)) = session {
                // Advance the Untitled-N counter past any restored slot so a
                // later File > New gets a unique name — a restored Untitled-1
                // plus File > New would otherwise produce a duplicate
                // Untitled-1. Mirrors OCaml / Python which advance on restore.
                crate::document::model::advance_next_untitled_past(
                    &restored.iter().map(|(f, _)| f.clone()).collect::<Vec<_>>(),
                );
                let tabs: Vec<TabState> = restored
                    .into_iter()
                    .map(|(filename, doc)| TabState::with_model(Model::new(doc, Some(filename))))
                    .collect();
                let active = saved_active.min(tabs.len().saturating_sub(1));
                (tabs, active)
            } else {
                (vec![], 0)
            };

        let mut st = Self {
            tabs,
            active_tab,
            active_tool: ToolKind::Selection,
            prior_tool_for_spacebar: None,
            app_config,
            workspace_layout,
            fill_on_top: true,
            color_panel_mode: super::color_panel_view::ColorMode::Hsb,
            app_default_fill: Some(Fill::new(Color::WHITE)),
            app_default_stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            swatch_libraries: crate::interpreter::workspace::Workspace::load()
                .map(|ws| ws.data().get("swatch_libraries").cloned().unwrap_or(serde_json::json!({})))
                .unwrap_or(serde_json::json!({})),
            brush_libraries: crate::interpreter::workspace::Workspace::load()
                .map(|ws| ws.data().get("brush_libraries").cloned().unwrap_or(serde_json::json!({})))
                .unwrap_or(serde_json::json!({})),
            gradient_libraries: crate::interpreter::workspace::Workspace::load()
                .map(|ws| ws.data().get("gradient_libraries").cloned().unwrap_or(serde_json::json!({})))
                .unwrap_or(serde_json::json!({})),
            pending_writes: Vec::new(),
            pending_menu: None,
            stroke_panel: StrokePanelState::default(),
            gradient_panel: GradientPanelState::default(),
            character_panel: CharacterPanelState::default(),
            paragraph_panel: ParagraphPanelState::default(),
            align_panel: AlignPanelState::default(),
            boolean_panel,
            opacity_panel: OpacityPanelState::default(),
            swatches_panel: SwatchesPanelState::default(),
            layers_drag_target: None,
            layers_drag_source: None,
            layers_search_query: String::new(),
            layers_type_filter: std::collections::HashSet::new(),
            layers_filter_dropdown_open: false,
            artboards_reference_point: "center".to_string(),
            artboards_rearrange_dirty: false,
            symbols_selected: None,
            properties_constrain: false,
            concepts_selected: None,
            panel_state: std::collections::HashMap::new(),
            menu_panel: None,
        };
        // The restored document in front takes the paint in hand, as any does.
        st.show_tab(active_tab);
        st
    }

    /// Load app config from localStorage, or return default.
    fn load_app_config() -> super::workspace::AppConfig {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(json) = web_sys::window()
                .and_then(|w| w.local_storage().ok()?)
                .and_then(|s| s.get_item(super::workspace::AppConfig::STORAGE_KEY).ok()?)
            {
                return super::workspace::AppConfig::from_json(&json);
            }
        }
        super::workspace::AppConfig::default()
    }

    /// The user's preference overrides (STATUS-jas item 37), saved across
    /// launches in localStorage beside the app config. Imported first, before
    /// anything reads state: `brushes_open_libraries` is initialised from them.
    /// The desktop build saves no app config, and none of these either.
    fn load_preference_overrides() {
        #[cfg(target_arch = "wasm32")]
        {
            const KEY: &str = "jas_preference_overrides";
            let storage = || web_sys::window().and_then(|w| w.local_storage().ok()?);
            if let Some(json) = storage().and_then(|s| s.get_item(KEY).ok()?) {
                crate::interpreter::preferences::load_overrides_json(&json);
            }
            fn save(json: &str) {
                if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok()?) {
                    let _ = s.set_item(KEY, json);
                }
            }
            crate::interpreter::preferences::set_persist_hook(Some(save));
        }
    }

    /// Save app config to localStorage.
    pub(crate) fn save_app_config(&self) {
        #[cfg(target_arch = "wasm32")]
        {
            if let Ok(json) = self.app_config.to_json() {
                if let Some(storage) = web_sys::window()
                    .and_then(|w| w.local_storage().ok()?)
                {
                    let _ = storage.set_item(super::workspace::AppConfig::STORAGE_KEY, &json);
                }
            }
        }
    }

    /// Try to load a named layout from localStorage. Returns None if not found.
    fn try_load_workspace_layout(_name: &str) -> Option<super::workspace::WorkspaceLayout> {
        #[cfg(target_arch = "wasm32")]
        {
            let key = super::workspace::WorkspaceLayout::storage_key_for(_name);
            if let Some(json) = web_sys::window()
                .and_then(|w| w.local_storage().ok()?)
                .and_then(|s| s.get_item(&key).ok()?)
            {
                return super::workspace::WorkspaceLayout::try_from_json(&json);
            }
        }
        None
    }

    /// Load a named dock layout from localStorage, or return default.
    fn load_workspace_layout(name: &str) -> super::workspace::WorkspaceLayout {
        Self::try_load_workspace_layout(name)
            .unwrap_or_else(|| super::workspace::WorkspaceLayout::named(name))
    }

    /// Load the "Workspace" working copy. If it doesn't exist, migrate
    /// from the current active_layout, or fall back to factory defaults.
    /// Always ensures the result is persisted under the "Workspace" key.
    fn load_or_migrate_workspace(
        config: &super::workspace::AppConfig,
    ) -> super::workspace::WorkspaceLayout {
        use super::workspace::WORKSPACE_LAYOUT_NAME;
        // Try loading "Workspace" directly
        if let Some(mut layout) = Self::try_load_workspace_layout(WORKSPACE_LAYOUT_NAME) {
            layout.name = WORKSPACE_LAYOUT_NAME.to_string();
            return layout;
        }
        // Migration: copy active_layout into "Workspace" and persist it
        let mut layout =
            if let Some(layout) = Self::try_load_workspace_layout(&config.active_layout) {
                layout
            } else {
                super::workspace::WorkspaceLayout::named(WORKSPACE_LAYOUT_NAME)
            };
        layout.name = WORKSPACE_LAYOUT_NAME.to_string();
        // Persist the migrated/default layout so it exists on next startup
        #[cfg(target_arch = "wasm32")]
        {
            let key = super::workspace::WorkspaceLayout::storage_key_for(WORKSPACE_LAYOUT_NAME);
            if let Ok(json) = layout.to_json() {
                if let Some(storage) = web_sys::window()
                    .and_then(|w| w.local_storage().ok()?)
                {
                    let _ = storage.set_item(&key, &json);
                }
            }
        }
        layout
    }

    /// Save the workspace layout to localStorage under the "Workspace" key.
    pub(crate) fn save_workspace_layout(&self) {
        #[cfg(target_arch = "wasm32")]
        {
            let key = super::workspace::WorkspaceLayout::storage_key_for(
                super::workspace::WORKSPACE_LAYOUT_NAME,
            );
            if let Ok(json) = self.workspace_layout.to_json() {
                if let Some(storage) = web_sys::window()
                    .and_then(|w| w.local_storage().ok()?)
                {
                    let _ = storage.set_item(&key, &json);
                }
            }
        }
    }

    /// Save the current workspace state as a named layout snapshot.
    pub(crate) fn save_layout_as(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case(super::workspace::WORKSPACE_LAYOUT_NAME)
        {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        {
            // Capture the active appearance from JS before serializing.
            let active_appearance = js_sys::eval("getActiveAppearance()")
                .ok()
                .and_then(|v| v.as_string())
                .unwrap_or_else(|| "dark_gray".to_string());
            self.workspace_layout.appearance = active_appearance;

            let key = super::workspace::WorkspaceLayout::storage_key_for(trimmed);
            // Temporarily set name for serialization
            let saved_name = self.workspace_layout.name.clone();
            self.workspace_layout.name = trimmed.to_string();
            if let Ok(json) = self.workspace_layout.to_json() {
                if let Some(storage) = web_sys::window()
                    .and_then(|w| w.local_storage().ok()?)
                {
                    let _ = storage.set_item(&key, &json);
                }
            }
            self.workspace_layout.name = saved_name;
        }
        self.app_config.register_layout(trimmed);
        self.app_config.active_layout = trimmed.to_string();
        self.save_app_config();
        self.save_workspace_layout();
    }

    /// Switch to a different named layout (load it as the working copy).
    pub(crate) fn switch_layout(&mut self, name: &str) {
        // Save current working copy
        self.save_workspace_layout();
        // Load the named layout as the new working copy
        self.workspace_layout = Self::load_workspace_layout(name);
        self.workspace_layout.name = super::workspace::WORKSPACE_LAYOUT_NAME.to_string();
        self.app_config.active_layout = name.to_string();
        self.save_app_config();
        // Persist as "Workspace"
        self.save_workspace_layout();
        self.show_appearance();
    }

    /// Take the appearance `name` for the working layout, and show it. It is a
    /// change of the layout, so it is saved with it.
    pub(crate) fn set_appearance(&mut self, name: &str) {
        self.workspace_layout.appearance = name.to_string();
        self.workspace_layout.bump();
        self.show_appearance();
    }

    /// Give the page (its `--jas-*` colours) the layout's own appearance. The
    /// panels and the dialogs read the same name, so whatever gives the state
    /// another layout calls this: without it a panel's words are in one
    /// appearance and the ground under them in another.
    pub(crate) fn show_appearance(&self) {
        #[cfg(target_arch = "wasm32")]
        {
            let name = serde_json::Value::String(self.workspace_layout.appearance.clone());
            let _ = js_sys::eval(&format!("applyAppearance({name})"));
        }
        #[cfg(all(test, not(target_arch = "wasm32")))]
        {
            SHOWN_APPEARANCES.with(|log| {
                log.borrow_mut().push(self.workspace_layout.appearance.clone());
            });
        }
    }

    /// Revert to the currently selected saved layout.
    pub(crate) fn revert_to_saved(&mut self) {
        let name = self.app_config.active_layout.clone();
        if name != super::workspace::WORKSPACE_LAYOUT_NAME {
            self.workspace_layout = Self::load_workspace_layout(&name);
            self.workspace_layout.name = super::workspace::WORKSPACE_LAYOUT_NAME.to_string();
            self.save_workspace_layout();
            self.show_appearance();
        }
    }

    /// Reset to factory defaults.
    pub(crate) fn reset_to_default(&mut self) {
        self.workspace_layout = super::workspace::WorkspaceLayout::named(
            super::workspace::WORKSPACE_LAYOUT_NAME,
        );
        self.app_config.active_layout =
            super::workspace::WORKSPACE_LAYOUT_NAME.to_string();
        self.save_app_config();
        self.save_workspace_layout();
        self.show_appearance();
    }

    pub(crate) fn tab(&self) -> Option<&TabState> {
        self.tabs.get(self.active_tab)
    }

    pub(crate) fn tab_mut(&mut self) -> Option<&mut TabState> {
        self.tabs.get_mut(self.active_tab)
    }

    /// The ACTIVE tab's isolation stack (empty with no tab open).
    pub(crate) fn isolation_stack(&self) -> &[Vec<usize>] {
        self.tabs.get(self.active_tab).map_or(&[], |t| t.model.isolation_stack.as_slice())
    }

    /// The ACTIVE tab's isolation stack, to change (`None` with no tab open).
    pub(crate) fn isolation_stack_mut(&mut self) -> Option<&mut Vec<Vec<usize>>> {
        self.tabs.get_mut(self.active_tab).map(|t| &mut t.model.isolation_stack)
    }

    /// The Layers panel's selection in the ACTIVE document (empty with no tab
    /// open). It names rows of one document, so it lives on that tab
    /// ([`TabPanelSelections`]).
    pub(crate) fn layers_panel_selection(&self) -> &[Vec<usize>] {
        match self.tabs.get(self.active_tab) {
            Some(tab) => &tab.panel_selections.layers,
            None => &[],
        }
    }

    /// The Artboards panel's selection in the ACTIVE document, by artboard id
    /// (empty with no tab open).
    pub(crate) fn artboards_panel_selection(&self) -> &[String] {
        match self.tabs.get(self.active_tab) {
            Some(tab) => &tab.panel_selections.artboards,
            None => &[],
        }
    }

    /// The Artboards panel's shift-click anchor in the ACTIVE document.
    pub(crate) fn artboards_panel_anchor(&self) -> Option<String> {
        self.tabs.get(self.active_tab)?.panel_selections.artboards_anchor.clone()
    }

    /// The ACTIVE document's panel selections, to change (`None` with no tab
    /// open: there is no document to hold one).
    pub(crate) fn panel_selections_mut(&mut self) -> Option<&mut TabPanelSelections> {
        self.tabs.get_mut(self.active_tab).map(|t| &mut t.panel_selections)
    }

    /// The Layers twirl's closed containers in the ACTIVE document, sorted
    /// (empty with no tab open).
    pub(crate) fn layers_collapsed_paths(&self) -> Vec<Vec<usize>> {
        let mut paths: Vec<Vec<usize>> = match self.tabs.get(self.active_tab) {
            Some(tab) => tab.panel_view.layers_collapsed.iter().cloned().collect(),
            None => Vec::new(),
        };
        paths.sort();
        paths
    }

    /// The Layers row being renamed inline in the ACTIVE document, if any.
    pub(crate) fn layers_renaming(&self) -> Option<Vec<usize>> {
        self.tabs.get(self.active_tab)?.panel_view.layers_renaming.clone()
    }

    /// The Layers row menu open in the ACTIVE document: (x, y, row path).
    pub(crate) fn layers_context_menu(&self) -> Option<(f64, f64, Vec<usize>)> {
        self.tabs.get(self.active_tab)?.panel_view.layers_context_menu.clone()
    }

    /// The artboard being renamed inline in the ACTIVE document, by id.
    pub(crate) fn artboards_renaming(&self) -> Option<String> {
        self.tabs.get(self.active_tab)?.panel_view.artboards_renaming.clone()
    }

    /// The ACTIVE document's panel display state, to change (`None` with no
    /// tab open: there is no document to hold it).
    pub(crate) fn panel_view_mut(&mut self) -> Option<&mut TabPanelView> {
        self.tabs.get_mut(self.active_tab).map(|t| &mut t.panel_view)
    }

    /// The Layers solo's soloed row in the ACTIVE document (`panel.solo_path`,
    /// as the YAML wrote it), or null.
    pub(crate) fn layers_solo_path(&self) -> serde_json::Value {
        self.tabs.get(self.active_tab).and_then(|t| t.panel_view.layers_solo_path.clone())
            .unwrap_or(serde_json::Value::Null)
    }

    /// The Layers solo's saved [path, visibility] pairs in the ACTIVE document
    /// (`panel.solo_saved`, as the YAML wrote them), or `[]`.
    pub(crate) fn layers_solo_saved(&self) -> serde_json::Value {
        self.tabs.get(self.active_tab).and_then(|t| t.panel_view.layers_solo_saved.clone())
            .unwrap_or_else(|| serde_json::json!([]))
    }

    pub(crate) fn add_tab(&mut self, tab: TabState) {
        self.tabs.push(tab);
        self.show_tab(self.tabs.len() - 1);
    }

    /// Bring the document at `index` to the front (File > New and Open, a click
    /// on a tab, a close that leaves another in front). The document in front
    /// holds the paint in hand (COLOR.md, "Where the DEFAULT colours live"): the
    /// fill and the stroke of the next shape are the app's, and the tools read
    /// them off the model, so it takes them here. Every change of the front
    /// document goes through this. Twin: JasSwift
    /// `WorkspaceState.giveTheFrontThePaint`.
    pub(crate) fn show_tab(&mut self, index: usize) {
        self.active_tab = index;
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.model.default_fill = self.app_default_fill;
            tab.model.default_stroke = self.app_default_stroke;
        }
    }

    pub(crate) fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        // `remove_tab` (actions.yaml): the tab to the LEFT of the one
        // removed, else the new first tab. A tab after the shown one keeps
        // it shown; a tab before it shifts its index down by one.
        let shown = if self.active_tab == index { index.saturating_sub(1) }
            else if self.active_tab > index { self.active_tab - 1 }
            else { self.active_tab };
        self.show_tab(shown);
    }

    pub(crate) fn set_tool(&mut self, kind: ToolKind) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            let active = self.active_tool;
            if let Some(tool) = tab.tools.get_mut(&active) {
                tool.deactivate(&mut tab.model);
            }
        }
        self.active_tool = kind;
    }

    /// Space is down: it lends the Hand tool until [`Self::give_back_space_tool`]
    /// (HAND_TOOL.md §Spacebar pass-through). A key held down says itself again.
    pub(crate) fn lend_hand_to_space(&mut self) {
        if self.active_tool == ToolKind::Hand || self.prior_tool_for_spacebar.is_some() { return; }
        self.prior_tool_for_spacebar = Some(self.active_tool);
        self.set_tool(ToolKind::Hand);
    }

    /// The tool that Space lent the Hand for comes back: Space was let go, or the window
    /// lost the keys and will not hear it let go. False when Space lent nothing.
    pub(crate) fn give_back_space_tool(&mut self) -> bool {
        let Some(prior) = self.prior_tool_for_spacebar.take() else { return false };
        self.set_tool(prior);
        true
    }

    /// Toggle which fill/stroke square is on top.
    pub(crate) fn toggle_fill_on_top(&mut self) {
        self.fill_on_top = !self.fill_on_top;
    }

    /// Shift+X, the toolbar's arrow and the Color panel's: the action
    /// `swap_fill_stroke` (`workspace/actions.yaml`), which the engine runs too.
    pub(crate) fn swap_fill_stroke(&mut self) {
        crate::interpreter::renderer::dispatch_action(
            "swap_fill_stroke", &serde_json::Map::new(), self);
    }

    /// The D key, the toolbar's reset and the Color panel's: the action
    /// `reset_fill_stroke` (`workspace/actions.yaml`), which the engine runs too.
    pub(crate) fn reset_fill_stroke_defaults(&mut self) {
        crate::interpreter::renderer::dispatch_action(
            "reset_fill_stroke", &serde_json::Map::new(), self);
    }

    /// Fill summary for the Color panel and fill/stroke widget (TSPAN.md,
    /// Row 623(b)). When a text-edit session is active on the active tool,
    /// summarises the selected character range (or the pending / caret fill at
    /// a bare caret); otherwise falls back to `selection_fill_summary`.
    pub(crate) fn active_fill_summary(&self) -> crate::document::controller::FillSummary {
        use crate::document::controller::{
            FillSummary, element_caret_fill, element_range_fill_summary, selection_fill_summary,
        };
        use crate::geometry::tspan::TspanFill;
        let Some(tab) = self.tab() else { return FillSummary::NoSelection };
        let doc = tab.model.document();
        if let Some(session) = tab.tools.get(&self.active_tool).and_then(|t| t.edit_session()) {
            if let Some(elem) = doc.get_element(&session.current_path()) {
                if session.has_selection() {
                    let (lo, hi) = session.selection_range();
                    return element_range_fill_summary(elem, lo, hi);
                }
                if let Some(pending) = session.pending_override.as_ref().and_then(|p| p.fill) {
                    return FillSummary::Uniform(match pending {
                        TspanFill::None => None,
                        TspanFill::Paint(f) => Some(f),
                    });
                }
                return FillSummary::Uniform(element_caret_fill(elem, session.insertion));
            }
        }
        selection_fill_summary(doc)
    }

    /// Route a fill colour write (`Some(color)` or `None` for no fill) into
    /// the active text-edit session when one is open (TSPAN.md, Row 623(b)).
    /// Returns `true` if handled by the edit session, `false` when no edit
    /// session is active so the caller falls through to the whole-element path.
    pub(crate) fn apply_fill_to_edit_session(&mut self, color: Option<Color>, live: bool) -> bool {
        use crate::document::controller::{apply_fill_to_tspan_range, element_caret_fill};
        use crate::document::model::NonUndoableIntent;
        use crate::geometry::element::Element;
        use crate::geometry::tspan::{Tspan, TspanFill};

        let active_tool = self.active_tool;
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return false };
        let session_info = tab.tools.get(&active_tool).and_then(|t| t.edit_session()).map(|s| {
            (s.current_path(), s.has_selection(), s.selection_range(), s.insertion)
        });
        let Some((path, has_sel, (lo, hi), caret)) = session_info else { return false };
        let doc = tab.model.document().clone();
        let Some(elem) = doc.get_element(&path) else { return false };
        if !matches!(elem, Element::Text(_) | Element::TextPath(_)) {
            return false;
        }
        if !has_sel {
            let tf = match color {
                Some(c) => {
                    let op = element_caret_fill(elem, caret).map_or(1.0, |f| f.opacity);
                    TspanFill::Paint(Fill { color: c, opacity: op })
                }
                None => TspanFill::None,
            };
            let mut tpl = Tspan::default_tspan();
            tpl.fill = Some(tf);
            if let Some(session) = tab.tools.get_mut(&active_tool).and_then(|t| t.edit_session_mut()) {
                session.set_pending_override(&tpl);
            }
            return true;
        }
        let new_elem = match elem {
            Element::Text(t) => {
                let mut nt = t.clone();
                nt.tspans = apply_fill_to_tspan_range(&t.tspans, t.fill, lo, hi, color);
                Element::Text(nt)
            }
            Element::TextPath(tp) => {
                let mut ntp = tp.clone();
                ntp.tspans = apply_fill_to_tspan_range(&tp.tspans, tp.fill, lo, hi, color);
                Element::TextPath(ntp)
            }
            _ => return false,
        };
        let new_doc = doc.replace_element(&path, new_elem);
        if live {
            tab.model.begin_live_gesture();
            tab.model.set_document_unbracketed(new_doc, NonUndoableIntent::LiveDrag);
        } else {
            tab.model.edit_document(new_doc);
        }
        true
    }

    /// Route a Color-panel colour edit (`"invert"` or `"complement"`) into the
    /// active text-edit session when fill is on top (TSPAN.md, Row 623(b)).
    /// Returns `true` if handled by the edit session.
    pub(crate) fn edit_fill_in_edit_session(&mut self, edit: &str) -> bool {
        use crate::document::controller::{
            element_caret_fill, element_range_fill_summary, transform_fill_in_tspan_range,
            Controller, FillSummary,
        };
        use crate::geometry::element::Element;
        use crate::geometry::tspan::{Tspan, TspanFill};

        if !self.fill_on_top {
            return false;
        }
        let active_tool = self.active_tool;
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return false };
        let session_info = tab.tools.get(&active_tool).and_then(|t| t.edit_session()).map(|s| {
            (
                s.current_path(),
                s.has_selection(),
                s.selection_range(),
                s.insertion,
                s.pending_override.as_ref().and_then(|p| p.fill),
            )
        });
        let Some((path, has_sel, (lo, hi), caret, pending_fill)) = session_info else { return false };
        let doc = tab.model.document().clone();
        let Some(elem) = doc.get_element(&path) else { return false };
        if !matches!(elem, Element::Text(_) | Element::TextPath(_)) {
            return false;
        }
        let xform = |fill: Fill| -> Fill {
            let nc = Controller::transform_color_edit(edit, fill.color);
            if nc == fill.color {
                fill
            } else {
                Fill { color: nc, opacity: fill.opacity }
            }
        };
        if !has_sel {
            let cur = match pending_fill {
                Some(TspanFill::None) => None,
                Some(TspanFill::Paint(f)) => Some(f),
                None => element_caret_fill(elem, caret),
            };
            if let Some(f) = cur {
                let nf = xform(f);
                if nf != f {
                    let mut tpl = Tspan::default_tspan();
                    tpl.fill = Some(TspanFill::Paint(nf));
                    if let Some(session) = tab.tools.get_mut(&active_tool).and_then(|t| t.edit_session_mut()) {
                        session.set_pending_override(&tpl);
                    }
                    tab.model.push_recent_color(nf.color.to_hex(), true, Some(10));
                }
            }
            return true;
        }
        let new_elem = match elem {
            Element::Text(t) => {
                let mut nt = t.clone();
                nt.tspans = transform_fill_in_tspan_range(&t.tspans, t.fill, lo, hi, &xform);
                Element::Text(nt)
            }
            Element::TextPath(tp) => {
                let mut ntp = tp.clone();
                ntp.tspans = transform_fill_in_tspan_range(&tp.tspans, tp.fill, lo, hi, &xform);
                Element::TextPath(ntp)
            }
            _ => return false,
        };
        let pushed_hex = match element_range_fill_summary(&new_elem, lo, hi) {
            FillSummary::Uniform(Some(nf)) => Some(nf.color.to_hex()),
            _ => None,
        };
        let new_doc = doc.replace_element(&path, new_elem);
        if new_doc.layers != doc.layers {
            tab.model.edit_document(new_doc);
            if let Some(hex) = pushed_hex {
                tab.model.push_recent_color(hex, true, Some(10));
            }
        }
        true
    }

    /// Set the active color (fill or stroke, per fill_on_top) and push to recent colors.
    ///
    /// A colour pick changes the COLOUR and nothing else: each selected
    /// element keeps its own width / cap / join / dash / arrowheads and its
    /// fill or stroke opacity, and so do the new-element defaults. This
    /// used to stamp `Stroke::new(color, default_width)` over the whole
    /// selection, which reset a 5pt dashed arrowheaded line to a plain 1pt
    /// stroke — the Color-panel twin of the Stroke-panel width clobber
    /// (STROKEWIDTH, 2026-07-24).
    pub(crate) fn set_active_color(&mut self, color: Color) {
        if self.fill_on_top && self.apply_fill_to_edit_session(Some(color), false) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.model.push_recent_color(color.to_hex(), true, Some(10));
            }
            return;
        }
        // Always update app-level defaults
        if self.fill_on_top {
            self.app_default_fill = Some(recolor_fill(self.app_default_fill, color));
        } else {
            self.app_default_stroke = Some(recolor_stroke(self.app_default_stroke, color));
        }
        // Update per-tab state if a document is open
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            if self.fill_on_top {
                tab.model.default_fill = Some(recolor_fill(tab.model.default_fill, color));
                if !tab.model.document().selection.is_empty() {
                    tab.model.with_txn(|m| Controller::map_selection_fill(
                        m, |f| Some(recolor_fill(f, color))));
                }
            } else {
                tab.model.default_stroke = Some(recolor_stroke(tab.model.default_stroke, color));
                if !tab.model.document().selection.is_empty() {
                    tab.model.with_txn(|m| Controller::map_selection_stroke_color(
                        m, |s| Some(recolor_stroke(s, color))));
                }
            }
            // Push to recent colors (move-to-front dedup, max 10), through
            // the one push, which stores the one form.
            tab.model.push_recent_color(color.to_hex(), true, Some(10));
        }
    }

    /// Set the active color (fill or stroke, per fill_on_top) without pushing to recent colors.
    /// Used for live slider drag updates.
    ///
    /// Also writes the new color to the active selection — without
    /// that, the canvas doesn't animate during drag (selection fill
    /// stays at its pre-drag color until release) and the Color panel's
    /// selection-priority live overrides keep the sliders / hex stuck
    /// on the stale selection value. Skip the snapshot so the per-tick
    /// drag doesn't bloat the undo stack — `set_active_color` (called
    /// on pointer-up) snapshots once for the whole drag. Colour-only,
    /// exactly like `set_active_color`.
    pub(crate) fn set_active_color_live(&mut self, color: Color) {
        if self.fill_on_top && self.apply_fill_to_edit_session(Some(color), true) {
            return;
        }
        // The live law is `colour_host`'s, shared with the engine's colour bar.
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            crate::interpreter::colour_host::apply_active_colour_live(
                &mut tab.model, self.fill_on_top, color);
        }
    }

    /// The person's commit of ONE Stroke panel field: written to the panel,
    /// then to the selection. A dash edit writes the whole pattern, so its
    /// other fields are first made the panel's own AS SHOWN: beside an element
    /// dashed 3 1 the panel's own 12 12 would erase them. The anchors shown
    /// are no part of the pattern, and the panel keeps its own.
    pub(crate) fn commit_stroke_field(&mut self, field: &str, value: &serde_json::Value) {
        if StrokeEditGroup::from_field(field) == Some(StrokeEditGroup::Dash) {
            self.stroke_panel = StrokePanelState {
                dash_align_anchors: self.stroke_panel.dash_align_anchors,
                ..self.shown_stroke_panel()
            };
        }
        self.stroke_panel.set_field(field, value);
        self.apply_stroke_panel_to_selection(field);
    }

    /// The Stroke panel's state with its dash fields as the panel shows them.
    pub(crate) fn shown_stroke_panel(&self) -> StrokePanelState {
        self.beside_the_document(|doc, default| self.stroke_panel.shown(doc, default))
    }

    /// What `f` makes of the open document and the stroke its next line takes:
    /// the document's default, as the tools read it, or the app's with no
    /// document open.
    pub(crate) fn beside_the_document<T>(
        &self, f: impl FnOnce(&crate::document::document::Document, Option<Stroke>) -> T,
    ) -> T {
        match self.tab() {
            Some(tab) => f(tab.model.document(), tab.model.default_stroke),
            None => f(&Default::default(), self.app_default_stroke),
        }
    }

    /// Apply ONE Stroke-panel edit to the active tab's selected element(s)
    /// and to both defaults. `edited` is the panel field key the person just
    /// committed (the keys `renderer::set_stroke_field` writes). The work is
    /// `interpreter::stroke_host`'s, which the engine calls too; this passes it
    /// the panel struct, and stores the new default as the app-wide one.
    pub(crate) fn apply_stroke_panel_to_selection(&mut self, edited: &str) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            // No document is open: the app-wide default is the one shown.
            if let Some(d) = self.app_default_stroke
                .and_then(|d| crate::interpreter::stroke_host::edited_default(d, &self.stroke_panel, edited))
            {
                self.app_default_stroke = Some(d);
            }
            return;
        };
        if let Some(d) = crate::interpreter::stroke_host::apply_stroke_panel_to_selection(
            &mut tab.model, &self.stroke_panel, edited)
        {
            self.app_default_stroke = Some(d);
        }
    }

    // NOTE: the Stroke panel reflects the selection (incl. the Weight
    // field, decision-5a) via build_live_panel_overrides in
    // workspace/dock_panel.rs — a per-render pull merged into the panel
    // scope. The former push-style sync_stroke_panel_from_selection was
    // dead (zero callers) and additionally mutated app_default_stroke
    // (the new-element default), which the display path must not do; it
    // was removed to avoid that landmine.

    /// Apply the current gradient panel state to the selected element(s).
    ///
    /// Builds a Gradient from the panel fields and writes it into either
    /// `fill_gradient` or `stroke_gradient` on each selected element
    /// (per `state.fill_on_top`). Phase 5 — the inverse of
    /// `sync_gradient_panel_from_selection`.
    ///
    /// Fill-type coupling per GRADIENT.md §Fill-type coupling: when the
    /// active attribute is solid/none and a panel edit triggers the
    /// promotion path, the seed gradient (from preview state) is what
    /// gets applied. The Fill / Stroke values themselves are left
    /// alone — the gradient field overrides paint at render time, but
    /// `fill.color` / `stroke.color` remain as the demote-target colour.
    /// One Gradient-slider gesture (WIDGET_EVENTS.md §The stops kind) over
    /// the panel struct, which is the web's slider store: the step from
    /// `gradient_host::stops_step` is written to the panel, and a finished
    /// gesture is applied to the selection (one undo step). `Ok(false)` is the
    /// contract's `inert`; `Err` is the refusal class.
    pub(crate) fn gradient_slider_gesture(&mut self, gesture: &str, params: &serde_json::Value)
                                          -> Result<bool, &'static str> {
        use crate::interpreter::gradient_host::{stops_from_json, stops_step, stops_to_json};
        // A gesture starts from the stops the panel shows, the selection's;
        // while one stands, the struct is its preview and is not re-read.
        if self.gradient_panel.press.is_null() {
            self.sync_gradient_panel_from_selection();
        }
        let gp = &self.gradient_panel;
        let Some(step) = stops_step(gesture, params, &stops_to_json(&gp.stops),
                                    gp.selected_stop_index, gp.selected_midpoint_index, &gp.press)? else {
            return Ok(false);
        };
        let gp = &mut self.gradient_panel;
        gp.stops = stops_from_json(&step.stops).ok_or("LawRefused")?;
        gp.selected_stop_index = step.stop;
        gp.selected_midpoint_index = step.midpoint;
        if let Some(snap) = step.snapshot {
            gp.press = snap;
        }
        if step.commit {
            self.apply_gradient_panel_keys(&[crate::interpreter::gradient_host::STOPS_KEY]);
        }
        Ok(true)
    }

    /// Apply the Gradient panel keys just written to the selection, each by
    /// the engine's own law (`gradient_host`), with the value the panel struct
    /// now holds: a render key sets that one field, and `gradient_stops` or a
    /// stop combo sets the stops. So a MIXED selection keeps each member's
    /// other fields (GRADIENT.md §Multi-selection, "each control is evaluated
    /// independently"), where applying the whole struct overwrote them. The
    /// inverse of [`Self::sync_gradient_panel_from_selection`].
    pub(crate) fn apply_gradient_panel_keys(&mut self, keys: &[&str]) {
        use crate::interpreter::gradient_host::{self as gh};
        use serde_json::json;
        let gp = &self.gradient_panel;
        let value = |k: &str| -> Option<serde_json::Value> {
            Some(match k {
                "gradient_type" => json!(gp.gtype),
                "gradient_angle" => json!(gp.angle),
                "gradient_aspect_ratio" => json!(gp.aspect_ratio),
                "gradient_method" => json!(gp.method),
                "gradient_dither" => json!(gp.dither),
                "gradient_stroke_sub_mode" => json!(gp.stroke_sub_mode),
                gh::VALUE_KEY => gp.value.clone(),
                _ => return None,
            })
        };
        let writes: Vec<(String, serde_json::Value)> = keys.iter().filter_map(|k| {
            if gh::is_render_key(k) {
                value(k).map(|v| (k.to_string(), v))
            } else if *k == gh::STOPS_KEY || *k == gh::MIDPOINT_KEY || gh::stop_field(k).is_some() {
                Some((gh::STOPS_KEY.to_string(), gh::stops_to_json(&gp.stops)))
            } else {
                None
            }
        }).collect();
        let fill_on_top = self.fill_on_top;
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            if !tab.model.document().selection.is_empty() && !writes.is_empty() {
                tab.model.with_txn(|m| {
                    for (k, v) in &writes {
                        if k == gh::STOPS_KEY {
                            gh::apply_stops(m, fill_on_top, v);
                        } else {
                            gh::apply_render_key(m, fill_on_top, k, v);
                        }
                    }
                });
            }
        }
        // First-edit-after-promotion clears the preview-state flag so
        // the panel UI removes its "not applied" indicator.
        self.gradient_panel.preview_state = false;
    }

    /// Demote the selection's active-attribute gradient back to a solid
    /// color. The new solid color is taken from the current
    /// `fill.color` / `stroke.color` if present (see
    /// GRADIENT.md §Fill-type coupling, demote-from-gradient rule —
    /// "first stop's color" is the spec but the existing solid color
    /// is functionally equivalent here since the seed-on-promote rule
    /// kept the original solid as `fill.color`).
    pub(crate) fn demote_gradient_panel_selection(&mut self) {
        let fill_on_top = self.fill_on_top;
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            if !tab.model.document().selection.is_empty() {
                tab.model.with_txn(|m| {
                    if fill_on_top {
                        Controller::set_selection_fill_gradient(m, None);
                    } else {
                        Controller::set_selection_stroke_gradient(m, None);
                    }
                });
            }
        }
    }

    /// Sync gradient panel state from the selection's active attribute
    /// (fill or stroke per `fill_on_top`). When the selection is uniform
    /// on a single gradient, panel fields populate from it. When mixed,
    /// fields stay at their current values and `selected_stop_index` is
    /// clamped (the renderer handles mixed-state display per
    /// GRADIENT.md §Multi-selection). When the active attribute is
    /// solid/none, `preview_state` is set true so the panel shows a
    /// seeded default; first edit will promote the attribute via the
    /// fill-type coupling rule (Phase 5).
    ///
    /// The read direction only; the write is
    /// [`Self::apply_gradient_panel_keys`].
    pub(crate) fn sync_gradient_panel_from_selection(&mut self) {
        use crate::geometry::element::{GradientMethod, GradientType, StrokeSubMode};
        use crate::interpreter::gradient_host::{self, SelectionGradient};

        let Some(tab) = self.tab() else { return; };
        // The reading and the seed are `gradient_host`'s, which the engine's
        // Gradient panel write calls too.
        let (g, seeded) = match gradient_host::selection_gradient(tab.model.document(), self.fill_on_top) {
            // No selection: panel keeps current defaults (acts as
            // "session defaults" mode, mirroring STROKE.md behavior).
            SelectionGradient::Empty => return,
            // Mixed selection: the slider and the stop combos show and edit
            // the FIRST member's stops (GRADIENT.md §Multi-selection); the
            // other fields stay at their current values.
            SelectionGradient::Mixed => {
                if let Some(stops) = gradient_host::live_values(tab.model.document(), self.fill_on_top)
                    .get("stops").and_then(gradient_host::stops_from_json) {
                    self.gradient_panel.stops = stops;
                }
                self.gradient_panel.preview_state = false;
                return;
            }
            // Uniform with gradient — populate the panel.
            SelectionGradient::Uniform(g) => (g, false),
            // Uniform without gradient (active attr is solid/none): the
            // seed per GRADIENT.md §Fill-type coupling, promote-from-solid
            // rule. The first edit (Phase 5) materialises it onto the
            // elements.
            SelectionGradient::Solid(c) => (gradient_host::seed_gradient(c), true),
        };
        let gp = &mut self.gradient_panel;
        gp.show(&g);
        if seeded {
            gp.selected_stop_index = 0;
            gp.selected_midpoint_index = -1;
        }
        gp.preview_state = seeded;
    }

    /// Get the active default paint color (fill or stroke, per fill_on_top):
    /// the per-document default, else the app default.
    ///
    /// Used to reach the app tier
    /// only in the `else` of `if let Some(tab)` — i.e. only with NO document
    /// open — so after File > New, whose fresh tab starts with an empty
    /// per-document tier, callers fell back to None while the panel beside them
    /// displayed the colour held above the tabs. `.or_else` is the same chain
    /// the display reader (`build_live_state_map`) and the slider reader
    /// (`build_live_panel_overrides`) already use, so all three answer the same
    /// default tiers (COLORTIERS repair 2).
    ///
    /// The SELECTION is not consulted here. The Color panel menu's Invert and
    /// Complement (and their `enabled_when` predicates in `color.yaml`) no
    /// longer read `active_color()`: both run through the YAML (`actions.yaml`
    /// via `dispatch_yaml_menu`, `color.yaml` via `panel_is_enabled`), which
    /// reads the selection's colour first and falls back to these same two
    /// default tiers, matching JasSwift (row 399) and `color_actions.json`.
    ///
    /// A None reaches here as None: the YAML None route (`set_active_color_none`)
    /// clears BOTH tiers.
    pub(crate) fn active_color(&self) -> Option<Color> {
        self.tab()
            .and_then(|tab| {
                if self.fill_on_top {
                    tab.model.default_fill.map(|f| f.color)
                } else {
                    tab.model.default_stroke.map(|s| s.color)
                }
            })
            .or_else(|| {
                if self.fill_on_top {
                    self.app_default_fill.map(|f| f.color)
                } else {
                    self.app_default_stroke.map(|s| s.color)
                }
            })
    }

    /// Get recent colors for the active tab.
    pub(crate) fn recent_colors(&self) -> &[String] {
        self.tab()
            .map(|tab| tab.model.recent_colors.as_slice())
            .unwrap_or(&[])
    }

    /// Read the canvas widget's current pixel dimensions and write
    /// them into the active tab's Model so doc.zoom.fit_* effects
    /// can compute the fit-to-viewport zoom factor without per-call
    /// canvas inspection. Called once per render via the App
    /// component's use_effect; idempotent — only mutates when the
    /// canvas size has actually changed.
    pub(crate) fn sync_viewport_dimensions(&mut self) {
        use wasm_bindgen::JsCast;
        use web_sys::HtmlCanvasElement;
        let Some(window) = web_sys::window() else { return; };
        let Some(document) = window.document() else { return; };
        let Some(canvas_el) = document.get_element_by_id("jas-canvas") else { return; };
        let canvas: HtmlCanvasElement = canvas_el.unchecked_into();
        let cw = canvas.client_width() as f64;
        let ch = canvas.client_height() as f64;
        if cw <= 0.0 || ch <= 0.0 { return; }
        // Cloned before the &mut borrow of self.tabs. Centring resolves
        // `active_document.current_artboard`, so it needs the Artboards
        // panel's selection, which lives on the tab.
        let panel_selection = self.artboards_panel_selection().to_vec();
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            let was_default = (tab.model.viewport_w - 888.0).abs() < 0.5
                && (tab.model.viewport_h - 900.0).abs() < 0.5;
            tab.model.viewport_w = cw;
            tab.model.viewport_h = ch;
            // If we were using the construction-time default
            // viewport, re-center the document on the real canvas
            // size now that we know it. Per ZOOM_TOOL.md
            // §Document-open behavior.
            if was_default {
                tab.model.center_view_on_current_artboard(&panel_selection);
            }
        }
    }

    pub(crate) fn repaint(&self) {
        let window = match web_sys::window() {
            Some(w) => w,
            None => return,
        };
        let document = match window.document() {
            Some(d) => d,
            None => return,
        };
        let canvas_el = match document.get_element_by_id("jas-canvas") {
            Some(el) => el,
            None => return,
        };
        let canvas: HtmlCanvasElement = canvas_el.unchecked_into();
        // Sync canvas internal resolution to its CSS layout size
        let cw = canvas.client_width() as u32;
        let ch = canvas.client_height() as u32;
        if cw > 0 && ch > 0 && (canvas.width() != cw || canvas.height() != ch) {
            canvas.set_width(cw);
            canvas.set_height(ch);
        }
        let ctx: CanvasRenderingContext2d = match canvas.get_context("2d") {
            Ok(Some(ctx)) => ctx.unchecked_into(),
            _ => return,
        };
        let w = canvas.width() as f64;
        let h = canvas.height() as f64;
        let tab = match self.tab() {
            Some(t) => t,
            None => return,
        };
        // Layer 1: canvas background (the pasteboard). Painted in
        // screen-space so it covers the viewport regardless of the
        // view transform applied below. Theme-pane gray matches the
        // surrounding pane chrome (resolved from --jas-pane-bg so
        // appearance switches propagate); artboard rects paint white
        // over the top of this in document-space.
        let pasteboard_bg = super::theme::css_var_value("jas-pane-bg", "#3c3c3c");
        ctx.set_fill_style_str(&pasteboard_bg);
        ctx.fill_rect(0.0, 0.0, w, h);

        // Apply view transform: zoom + pan. The renderer draws in
        // document coordinates; the canvas context transforms them
        // into screen pixels. Tool overlays are drawn AFTER
        // restoring the identity transform because their tool-state
        // coordinates (press_x, cursor_x, etc.) are already in
        // viewport-local pixel space.
        // RAII-balanced (canvas::ctx_guard::CtxSaveGuard); dropped explicitly
        // below where the manual restore() stood, because the tool-overlay
        // pass that follows must run in the POPPED (screen-space) state.
        let ctx_guard = crate::canvas::ctx_guard::CtxSaveGuard::new(&ctx);
        ctx.translate(tab.model.view_offset_x, tab.model.view_offset_y).ok();
        ctx.scale(tab.model.zoom_level, tab.model.zoom_level).ok();
        let layers_isolation = tab.model.isolation_stack.last().map(|p| p.as_slice());
        render::render(
            &ctx,
            w,
            h,
            tab.model.document(),
            self.boolean_panel.precision,
            self.artboards_panel_selection(),
            tab.model.mask_isolation_path.as_deref(),
            layers_isolation,
            &self.brush_libraries,
            // Phase 4b: install the Model's already-built persistent index
            // (O(1) clone) instead of rebuilding per paint.
            tab.model.id_index(),
            // Phase 4c: epoch the reference-geometry recompute cache off the
            // Model's generation (cleared on any edit / undo / redo).
            tab.model.generation(),
            // The anchor squares are a fixed screen size (finding 9).
            tab.model.zoom_level,
        );
        drop(ctx_guard);

        // Draw tool overlay (in screen-space, post-transform).
        //
        // ⭐ ROW DU / NODE 5: the overlay now travels the SAME seam as the
        // document -- `draw_overlay` takes a `&mut dyn Painter`, and the web
        // path reaches its canvas through the `Canvas2dPainter` adapter that
        // `canvas::render` has always used. `OverlayCtx` is the canvas-shaped
        // facade the YAML tools draw into; the picture is unchanged, which is
        // exactly what the web goldens + the live overlay assert.
        //
        // `new` rather than `at_frame`: the transform guard above is already
        // dropped, so `ctx` is back at the base frame, and an overlay opens no
        // layer (no groups, no masks) -- the case `at_frame` exists for.
        if let Some(tool) = tab.tools.get(&self.active_tool) {
            let mut painter = crate::painter::canvas2d::Canvas2dPainter::new(&ctx);
            let mut octx = crate::painter::overlay_ctx::OverlayCtx::new(&mut painter);
            tool.set_document_facts(&self.artboard_tool_facts());
            tool.sync_global_state(&crate::workspace::dock_panel::build_tool_state_map(self));
            tool.draw_overlay(&tab.model, &mut octx);
            octx.finish();
        }
    }

    /// Whether the first selected Text / TextPath has an empty
    /// ``line_height`` (i.e. leading is in Auto mode = 120% of
    /// font_size). Read by the panel's DISPLAY side so the Leading field
    /// tracks a committed font size while Auto is in effect.
    ///
    /// The apply no longer depends on it: `CharacterEditGroup::FontSize`
    /// owns only the size, so an absent `line-height` survives a size edit
    /// and Auto re-derives against the new size on its own.
    pub(crate) fn character_element_has_auto_leading(&self) -> bool {
        use crate::geometry::element::Element;
        let Some(tab) = self.tab() else { return false; };
        let Some(es) = tab.model.document().selection.first() else { return false; };
        match tab.model.document().get_element(&es.path) {
            Some(Element::Text(t)) => t.line_height.is_empty(),
            Some(Element::TextPath(tp)) => tp.line_height.is_empty(),
            _ => false,
        }
    }

    /// The first selected Text / TextPath's own ``font_size``, or `None`
    /// when the selection holds no text.
    ///
    /// The Leading group's Auto test is against the ELEMENT's size, and
    /// this port's panel state cannot represent an ABSENT leading (its
    /// `leading` is a plain `f64` where Swift and the reference hold an
    /// optional). So the nullable-clear path materialises the element's
    /// own Auto value here, which the law then recognises as Auto — the
    /// same outcome the other two ports reach from absence.
    pub(crate) fn character_element_font_size(&self) -> Option<f64> {
        use crate::geometry::element::Element;
        let tab = self.tab()?;
        let es = tab.model.document().selection.first()?;
        match tab.model.document().get_element(&es.path) {
            Some(Element::Text(t)) => Some(t.font_size),
            Some(Element::TextPath(tp)) => Some(tp.font_size),
            _ => None,
        }
    }

    /// The Auto leading value for the selected element: 120% of ITS font
    /// size, falling back to the panel's when the selection holds no text.
    pub(crate) fn character_auto_leading(&self) -> f64 {
        self.character_element_font_size()
            .unwrap_or(self.character_panel.font_size) * 1.2
    }

    /// Post-write hook for Character-panel field dispatches. When the
    /// user changes ``font_size`` and the selected element's
    /// ``line_height`` is empty (Auto), bump ``character_panel.leading``
    /// so the panel's Leading FIELD keeps displaying the Auto-derived
    /// value (= ``font_size × 1.2``) instead of the pre-edit number.
    ///
    /// This is now display-only: the field-scoped apply writes only the
    /// size, so the element's empty ``line-height`` survives on its own
    /// (`CharacterEditGroup::FontSize`). Under the whole-rebuild law the
    /// hook was load-bearing — without it Auto materialised into a stale
    /// numeric override the moment the user nudged the size.
    pub(crate) fn character_panel_post_write(&mut self, key: &str) {
        if key == "font_size" && self.character_element_has_auto_leading() {
            self.character_panel.leading = self.character_panel.font_size * 1.2;
        }
    }

    /// Whether the active tool is typing text.
    pub(crate) fn is_typing(&self) -> bool {
        self.tab().and_then(|tab| tab.tools.get(&self.active_tool)).is_some_and(|t| t.is_editing())
    }

    /// Run the Edit command `action` in the typing session open in the active
    /// tab, or answer `false` and run nothing (`tools::run_in_text_session`).
    pub(crate) fn run_in_text_session(&mut self, action: &str) -> bool {
        let kind = self.active_tool;
        let Some(tab) = self.tab_mut() else { return false };
        let Some(tool) = tab.tools.get_mut(&kind) else { return false };
        crate::tools::run_in_text_session(tool.as_mut(), &mut tab.model, action)
    }

    /// Push the Character panel state to the selected text element(s) —
    /// FIELD-SCOPED.
    ///
    /// `edited` names the panel field the user just committed. Only the
    /// [`CharacterEditGroup`] that field owns is taken from panel state;
    /// every other character attribute is preserved from the element being
    /// edited, per element. A field that owns no element attribute (the
    /// seven `snap_*` flags, the section-visibility flags) writes NOTHING —
    /// not even an undo step.
    ///
    /// This is the law because the panel is not a picture of the selection:
    /// most of its controls display panel state, so an apply that rebuilt
    /// the whole attribute set imposed values the user never chose. Nudging
    /// Tracking on a 30pt bold italic underlined Georgia run reset it to the
    /// panel's 12pt sans-serif defaults — sixteen attributes clobbered by
    /// one edit. See `transcripts/CHARACTER.md` "The field-scoped apply
    /// law"; the reference states the field → group table in
    /// `workspace_interpreter/character_law.py`.
    ///
    /// No-op when no tab is active, when the selection is empty, or when
    /// the selected element is not a Text / TextPath.
    pub(crate) fn apply_character_panel_to_selection(&mut self, edited: &str) {
        use crate::geometry::element::Element;
        // A field owning no element attribute must not reach the document.
        let Some(group) = CharacterEditGroup::from_field(edited) else { return };
        let cp = self.character_panel.clone();
        let active_tool = self.active_tool;
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return };

        // Phase 3: route to next-typed-character state when there is
        // an active edit session with a bare caret (no range
        // selection). The panel's widget click should prime the
        // session's pending override rather than rewrite the whole
        // element.
        let pending_route: Option<(Vec<usize>, Option<crate::geometry::tspan::Tspan>)> = {
            let doc = tab.model.document();
            let session_path_and_selection =
                tab.tools.get_mut(&active_tool).and_then(|tool| {
                    let s = tool.edit_session_mut()?;
                    if s.has_selection() { return None; }
                    Some(s.path.clone())
                });
            session_path_and_selection.and_then(|path| {
                let elem = doc.get_element(&path)?;
                // The group's SIBLING fields come from the element here too
                // (see `cp_with_element_siblings`), so priming the next-typed
                // character cannot drop a decoration token the element has.
                // Restricting the template to the edited group is banked in
                // CHARACTER.md's follow-ups: replacing the WHOLE template is
                // this route's existing semantic.
                let cp = match character_attrs_of(elem) {
                    Some(base) => cp_with_element_siblings(&cp, &base, group),
                    None => cp.clone(),
                };
                let template = build_panel_pending_template(&cp, elem);
                Some((path, template))
            })
        };
        if let Some((_path, template)) = pending_route {
            let tool = tab.tools.get_mut(&active_tool).unwrap();
            let session = tool.edit_session_mut().unwrap();
            // Replace semantics for typographic fields, preserving any pending
            // fill primed by the Color panel (TSPAN.md, Row 623).
            let preserved_fill = session.pending_override.as_ref().and_then(|p| p.fill);
            session.clear_pending_override();
            if let Some(mut tspan) = template {
                if tspan.fill.is_none() {
                    tspan.fill = preserved_fill;
                }
                session.set_pending_override(&tspan);
            } else if let Some(fill) = preserved_fill {
                let mut tspan = crate::geometry::tspan::Tspan::default_tspan();
                tspan.fill = Some(fill);
                session.set_pending_override(&tspan);
            }
            return;
        }

        // Per-range write: when the active edit session has a range
        // selection, apply the panel state to that range only via
        // split_range + merge_tspan_overrides + merge. The rest of
        // the edited element is left untouched (per TSPAN.md
        // "Character attribute writes (from panels)").
        let range_route: Option<(Vec<usize>, usize, usize)> = {
            tab.tools.get_mut(&active_tool).and_then(|tool| {
                let s = tool.edit_session_mut()?;
                if !s.has_selection() { return None; }
                let (lo, hi) = s.selection_range();
                Some((s.current_path(), lo, hi))
            })
        };
        if let Some((path, lo, hi)) = range_route {
            // A group with no tspan-level representation can express nothing
            // on a range, so it must not push an undo step that changes
            // nothing — the same clause a UI-only field gets.
            if !group.writes_tspan_field() { return; }
            let doc = tab.model.document().clone();
            // Field-scoped here too: build the panel's override template,
            // then clear every field outside the edited group so
            // merge_tspan_overrides leaves the range's other attributes
            // alone. Without the restriction a Tracking edit on a selected
            // range stamped the panel's family / size / weight / decoration
            // over it — the same clobber as the whole-element route. The
            // edited group's SIBLING fields come from the ELEMENT, never from
            // panel state (`cp_with_element_siblings`).
            let base_opt = doc.get_element(&path).and_then(character_attrs_of);
            let cp = match &base_opt {
                Some(base) => cp_with_element_siblings(&cp, base, group),
                None => cp.clone(),
            };
            let mut overrides = build_panel_full_overrides_with_base(&cp, base_opt.as_ref());
            group.restrict_tspan_overrides(&mut overrides);
            if let Some(elem) = doc.get_element(&path) {
                let new_elem = match elem {
                    Element::Text(t) => {
                        let new_tspans = apply_overrides_to_tspan_range_with_elem(
                            &t.tspans, lo, hi, &overrides, Some(elem));
                        let mut new_t = t.clone();
                        new_t.tspans = new_tspans;
                        Some(Element::Text(new_t))
                    }
                    Element::TextPath(tp) => {
                        let new_tspans = apply_overrides_to_tspan_range_with_elem(
                            &tp.tspans, lo, hi, &overrides, Some(elem));
                        let mut new_tp = tp.clone();
                        new_tp.tspans = new_tspans;
                        Some(Element::TextPath(new_tp))
                    }
                    _ => None,
                };
                if let Some(new_elem) = new_elem {
                    let new_doc = doc.replace_element(&path, new_elem);
                    tab.model.edit_document(new_doc);
                }
            }
            return;
        }

        // WHOLE-ELEMENT ROUTE: the one route the engine also has, so it is
        // the shared host's (W2b-6). The two routes above are NOT shared —
        // both read the active tool's edit session, which the engine has no
        // instance of. Self-bracketing single write, so a multi-element font
        // change is one undo step (OP_LOG.md Increment 1).
        crate::interpreter::character_host::apply_to_selection(&mut tab.model, &cp, edited);
    }

    /// Push the typed paragraph panel state onto every paragraph
    /// wrapper tspan inside the selection. The wrapper tspan is the
    /// one whose `jas_role == "paragraph"`. Per the identity-value
    /// rule, attributes equal to their default are *omitted* (set to
    /// `None`) rather than written. Phase 4.
    ///
    /// The seven alignment radio bools collapse to one
    /// `(text_align, text_align_last)` pair per the §Alignment
    /// sub-mapping; for point text / text-on-path, the same selection
    /// drives `text_anchor` on the parent `<text>` element instead.
    /// Bullets and numbered_list both write the single
    /// `jas_list_style` attribute (mutual exclusion is enforced by
    /// the setter, so at most one is non-empty).
    pub(crate) fn apply_paragraph_panel_to_selection(&mut self) {
        let pp = self.paragraph_panel.clone();
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return };
        crate::interpreter::paragraph_host::apply_to_selection(&mut tab.model, &pp);
    }

    pub(crate) fn apply_paragraph_field_to_selection(&mut self, key: &str, value: &serde_json::Value) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return };
        crate::interpreter::paragraph_host::apply_field_value(&mut tab.model, key, value);
    }

    /// Reset every Paragraph panel control to its default per
    /// PARAGRAPH.md §Reset Panel and *remove* the corresponding
    /// `jas:*` / `text-*` attributes from every paragraph wrapper
    /// tspan in the selection (identity-value rule: defaults appear
    /// as absence). Phase 4.
    pub(crate) fn reset_paragraph_panel(&mut self) {
        self.paragraph_panel = ParagraphPanelState::default();
        self.apply_paragraph_panel_to_selection();
    }

    /// Reset every Align panel control to its default per ALIGN.md
    /// §Panel menu Reset Panel: align_to = Selection, key object
    /// path cleared, distribute_spacing = 0, use_preview_bounds =
    /// false.
    pub(crate) fn reset_align_panel(&mut self) {
        self.align_panel = AlignPanelState::default();
        self.set_align_key(None);
    }

    /// Make a compound shape from the current selection. Wraps
    /// `Controller::make_compound_shape`; a snapshot effect runs
    /// first per the yaml dispatch order, so each click is one
    /// undoable transaction.
    pub(crate) fn apply_make_compound_shape(&mut self) {
        if let Some(tab) = self.tab_mut() {
            crate::document::controller::Controller::make_compound_shape(&mut tab.model);
        }
    }

    /// Release every selected compound shape, restoring its
    /// operands. See `Controller::release_compound_shape`.
    pub(crate) fn apply_release_compound_shape(&mut self) {
        if let Some(tab) = self.tab_mut() {
            crate::document::controller::Controller::release_compound_shape(&mut tab.model);
        }
    }

    /// End every selected live transform operation, keeping the drawing. See
    /// `Controller::release_transform`.
    pub(crate) fn apply_release_transform(&mut self) {
        if let Some(tab) = self.tab_mut() {
            crate::document::controller::Controller::release_transform(&mut tab.model);
        }
    }

    /// Expand every selected compound shape to static polygons, through the
    /// shared `boolean_host` the engine also calls (W2b-13).
    pub(crate) fn apply_expand_compound_shape(&mut self) {
        if let Some(tab) = self.tab_mut() {
            crate::interpreter::boolean_host::run(
                &mut tab.model, "expand_compound_shape",
                &crate::document::controller::BooleanOptions::default(),
            );
        }
    }

    /// Apply one of the nine destructive boolean operations, through the
    /// shared `boolean_host` (W2b-13). Reads options from `self.boolean_panel`
    /// (edited by the Boolean Options dialog); the engine reads the same five
    /// from its store.
    pub(crate) fn apply_boolean_operation(&mut self, op: &str) {
        let options = crate::document::controller::BooleanOptions {
            precision: self.boolean_panel.precision,
            remove_redundant_points: self.boolean_panel.remove_redundant_points,
            divide_remove_unpainted: self.boolean_panel.divide_remove_unpainted,
            apply_simplify_after_op: self.boolean_panel.apply_simplify_after_op,
            simplify_precision: self.boolean_panel.simplify_precision,
        };
        let key = format!("boolean_{op}");
        if let Some(tab) = self.tab_mut() {
            // One transaction wraps the boolean op and its optional post-op
            // auto-simplify so the pair is a single undo entry — one journaled
            // Transaction (OP_LOG.md §5). The host never brackets (S7), so both
            // of its edits join this one.
            tab.model.with_txn(|m| {
                crate::interpreter::boolean_host::run(m, &key, &options);
            });
        }
    }

    /// Create a compound shape from the current selection using the
    /// named operation (one of union / subtract_front / intersection
    /// / exclude), through the shared `boolean_host` (W2b-13). Fired by
    /// Alt+click on the four Shape Mode buttons.
    pub(crate) fn apply_compound_creation(&mut self, op_name: &str) {
        let key = format!("boolean_{op_name}_compound");
        if let Some(tab) = self.tab_mut() {
            crate::interpreter::boolean_host::run(
                &mut tab.model, &key,
                &crate::document::controller::BooleanOptions::default(),
            );
        }
    }

    /// Reset the Boolean panel's transient state. Clears last_op
    /// (so Repeat becomes a no-op) without touching the Boolean
    /// Options fields.
    pub(crate) fn reset_boolean_panel(&mut self) {
        self.boolean_panel.last_op = None;
    }

    /// Re-apply the most-recent boolean operation (destructive or
    /// compound-creating) on the current selection. No-op when
    /// `boolean_panel.last_op` is None. Make / Release / Expand
    /// Compound Shape are non-repeatable per BOOLEAN.md §Repeat
    /// state so they never populate last_op.
    pub(crate) fn apply_repeat_boolean_operation(&mut self) {
        let last = match self.boolean_panel.last_op.clone() {
            Some(s) => s,
            None => return,
        };
        if let Some(op) = last.strip_suffix("_compound") {
            self.apply_compound_creation(op);
        } else {
            self.apply_boolean_operation(&last);
        }
    }

    /// Execute one of the 14 Align panel operations by name, on the active
    /// tab's model. The work is `interpreter::align_host`'s, which the native
    /// engine shares; this hands it `self.align_panel` and the Artboards
    /// panel's selection.
    ///
    /// The yaml-emitted `snapshot` effect runs first in production, so a
    /// button press is a single undoable transaction (ALIGN.md §Undo
    /// semantics).
    pub(crate) fn apply_align_operation(&mut self, op: &str) {
        let input = crate::interpreter::align_host::AlignInput {
            align_to: self.align_panel.align_to,
            key_object_path: self.align_key(),
            distribute_spacing: self.align_panel.distribute_spacing,
            use_preview_bounds: self.align_panel.use_preview_bounds,
            artboard_selection: self.artboards_panel_selection().to_vec(),
        };
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return; };
        crate::interpreter::align_host::apply_align_operation(&mut tab.model, op, &input);
    }

    /// Canvas-click intercept for key-object designation. Per
    /// ALIGN.md §Align To target, when `align_to == KeyObject` a
    /// canvas click at (x, y) designates the hit selected element
    /// as the key, toggles off if it hits the current key, or
    /// clears the key when the click falls outside any selected
    /// element.
    ///
    /// Returns `true` when the click was consumed (selection tool
    /// should not see it) and `false` when Align To is not in
    /// key-object mode (click falls through to the tool).
    /// The Gradient panel eyedropper's press (row 198, step 4), in the web
    /// canvas's order before the Align intercept and the tool: when the pick
    /// is armed, disarm it and write the colour the engine's
    /// `gradient_host::stop_colour_at` samples at canvas (`x`, `y`) to the
    /// selected stop of the selection, by the stop-colour law. `true` when the
    /// press was the pick's, hit or miss; the tool must not see it.
    pub(crate) fn try_pick_gradient_stop(&mut self, x: f64, y: f64) -> bool {
        use crate::interpreter::gradient_host as gh;
        if !self.gradient_panel.picking {
            return false;
        }
        self.gradient_panel.picking = false;
        let fill_on_top = self.fill_on_top;
        let Some(colour) = self.tabs.get(self.active_tab)
            .and_then(|tab| gh::stop_colour_at(&tab.model, x, y, fill_on_top)) else { return true };
        self.sync_gradient_panel_from_selection();
        let gp = &mut self.gradient_panel;
        if let Some((stops, _)) = gh::set_stop_color(&gp.stops, gp.selected_stop_index, &serde_json::json!(colour)) {
            gp.stops = stops;
            self.apply_gradient_panel_keys(&[gh::STOPS_KEY]);
        }
        true
    }

    /// The eyedropper's Escape (row 198, GRADIENT.md EYEDROPPER_BUTTON), the
    /// engine's `gradient_host::cancel_pick` on the web's state: when the pick
    /// is armed, disarm it. `true` when the Escape was the pick's; nothing
    /// else may see it.
    pub(crate) fn try_cancel_gradient_pick(&mut self) -> bool {
        std::mem::replace(&mut self.gradient_panel.picking, false)
    }

    /// The Align key object of the ACTIVE document (ALIGN.md §Panel state).
    /// It is the tab's model's key watch, so another tab never sees it (the
    /// Mac keeps it in the document's model store, the engine in its one
    /// document session), and a document write that leaves it out of the
    /// selection has already marked it dropped, on every route: read here,
    /// a dropped key is no key.
    pub(crate) fn align_key(&self) -> Option<crate::document::document::ElementPath> {
        self.tabs.get(self.active_tab)?.model.key_watch()
            .filter(|w| !w.dropped).map(|w| w.path.clone())
    }

    /// Designate, replace or clear the ACTIVE document's Align key object.
    /// With no tab open there is no document to hold one.
    pub(crate) fn set_align_key(&mut self, key: Option<crate::document::document::ElementPath>) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.model.set_key_watch(key.map(|path| crate::document::model::KeyWatch { path, dropped: false }));
        }
    }

    pub(crate) fn try_designate_align_key_object(&mut self, x: f64, y: f64) -> bool {
        if self.align_panel.align_to != AlignTo::KeyObject {
            return false;
        }
        let Some(tab) = self.tabs.get(self.active_tab) else { return true; };
        // Caller passes canvas-element coordinates. The hit, the toggle and
        // the clear are `align_host`'s, which the engine's pointer route
        // calls too.
        let key = crate::interpreter::align_host::designate_key_object(
            &tab.model, self.align_key().as_ref(), x, y);
        self.set_align_key(key);
        true
    }

    /// Commit the 11 Justification-dialog field values onto every
    /// paragraph wrapper tspan in the selection, through the engine's own
    /// law ([`paragraph_host::apply_justification_dialog`]). Phase 8.
    ///
    /// [`paragraph_host::apply_justification_dialog`]: crate::interpreter::paragraph_host::apply_justification_dialog
    pub(crate) fn apply_justification_dialog_to_selection(
        &mut self,
        v: crate::interpreter::paragraph_host::JustificationDialogValues,
    ) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return };
        crate::interpreter::paragraph_host::apply_justification_dialog(&mut tab.model, &v);
    }

    /// Commit the 8 Hyphenation-dialog field values onto every paragraph
    /// wrapper tspan in the selection, through the engine's own law
    /// ([`paragraph_host::apply_hyphenation_dialog`]). The master also
    /// mirrors into the typed panel state, so the main panel's checkbox
    /// reflects the commit before the next selection-change sync. Phase 9.
    ///
    /// [`paragraph_host::apply_hyphenation_dialog`]: crate::interpreter::paragraph_host::apply_hyphenation_dialog
    pub(crate) fn apply_hyphenation_dialog_to_selection(
        &mut self,
        v: crate::interpreter::paragraph_host::HyphenationDialogValues,
    ) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return };
        crate::interpreter::paragraph_host::apply_hyphenation_dialog(&mut tab.model, &v);
        if let Some(h) = v.hyphenate {
            self.paragraph_panel.hyphenate = h;
        }
    }

    /// Mirror the selection's paragraph wrapper attributes into the
    /// typed paragraph panel state. Called by the selection-change
    /// observer so the panel reflects the selection. When wrappers
    /// disagree the typed field stays at its prior value (the panel
    /// renderer's mixed-state aggregator independently shows blank).
    /// Phase 4.
    pub(crate) fn sync_paragraph_panel_from_selection(&mut self) {
        // W2b-7: the law is the ungated host's, because the ENGINE needs the
        // same pre-write sync — a whole-panel apply writes every field, so the
        // base must agree with the document or one edit stamps stale values
        // over the rest. This is the web path's door to it.
        let wrappers = match self.tab() {
            Some(tab) => crate::interpreter::paragraph_host::effective_selected_wrappers(
                tab.model.document()),
            None => return,
        };
        crate::interpreter::paragraph_host::sync_from_wrappers(
            &mut self.paragraph_panel, &wrappers);
    }
}

/// Map the seven alignment radio bools to a `(text_align,
/// text_align_last)` pair per PARAGRAPH.md §Alignment sub-mapping
/// (area text). Returns `(None, None)` for the default
/// `ALIGN_LEFT_BUTTON` so it is omitted per identity-value rule.
/// Normalize the paragraph-wrapper layout for a text element's
/// tspans, returning the wrapper indices (always >= 1 after this
/// call). Wrapper tspans must be **empty**-content markers — the
/// paragraph's body lives in subsequent body tspans until the next
/// wrapper or end-of-tspans. Two corruption modes are repaired
/// here:
///
/// 1. No wrapper at all → prepend a fresh empty wrapper at index 0.
/// 2. A wrapper carries non-empty content (legacy "promote first
///    tspan" path) → demote it to a body tspan (clear `jas_role`,
///    keep its content) and prepend a fresh empty wrapper that
///    inherits the legacy wrapper's paragraph attributes.
///
/// `build_segments_from_text` doesn't count wrapper-tspan content
/// toward the segment's char range, so leaving body chars on a
/// wrapper makes the layout's effective slice shorter than the
/// rendered string — the user sees the paragraph collapse to a
/// single line the moment any Paragraph-panel control is clicked.
///
/// Used by every paragraph apply path, all in `paragraph_host`:
/// `apply_to_selection`, `apply_justification_dialog` and
/// `apply_hyphenation_dialog`.
/// Build a `Tspan` override template from the Character panel state
/// that forces every panel-driven field onto the targeted tspans
/// regardless of element-level defaults. Used by the per-range
/// Character-panel write path.
///
/// Scope mirrors [`build_panel_pending_template`]: font-family,
/// font-size, font-weight, font-style, text-decoration,
/// text-transform, font-variant, xml-lang, rotate. Complex
/// attributes still write to the element.
///
/// Unlike the pending template, this builder does NOT diff against
/// element values — clicking Regular with a bold range should clear
/// the bold explicitly, which requires emitting `Some("normal")`,
/// not "nothing changed". Identity-omission (collapsing overrides
/// that match the parent element) is a future optimization.
pub(crate) fn build_panel_full_overrides(
    cp: &CharacterPanelState,
) -> crate::geometry::tspan::Tspan {
    build_panel_full_overrides_with_base(cp, None)
}

/// Same as [`build_panel_full_overrides`] but preserves foreign element values
/// (`overline`, `lowercase`/`capitalize`, foreign `font-variant`, unreadable
/// `baseline-shift` like `4px`/`30%`) matching `character_with_group` (Item 271).
pub(crate) fn build_panel_full_overrides_with_base(
    cp: &CharacterPanelState,
    base: Option<&CharacterAttrs>,
) -> crate::geometry::tspan::Tspan {
    use crate::geometry::tspan::Tspan;
    let mut t = Tspan::default_tspan();
    t.font_family = Some(cp.font_family.clone());
    t.font_size = Some(cp.font_size);
    // Unknown style names leave font_weight/font_style alone (matching
    // the element-write semantics) — pasteStyleName returns None.
    if let Some((fw, fst)) = parse_style_name(&cp.style_name) {
        t.font_weight = Some(fw);
        t.font_style = Some(fst);
    }
    let base_td = base.map(|b| b.text_decoration.as_str()).unwrap_or("");
    let td_str = text_decoration_with_flags(base_td, cp.underline, cp.strikethrough);
    let parts: Vec<String> = td_str
        .split_whitespace()
        .filter(|tok| *tok != "none")
        .map(String::from)
        .collect();
    t.text_decoration = Some(parts);
    t.text_transform = Some(if cp.all_caps {
        "uppercase".into()
    } else if let Some(b) = base {
        if b.text_transform == "uppercase" { String::new() } else { b.text_transform.clone() }
    } else {
        String::new()
    });
    t.font_variant = Some(if cp.small_caps && !cp.all_caps {
        "small-caps".into()
    } else if let Some(b) = base {
        if b.font_variant == "small-caps" { String::new() } else { b.font_variant.clone() }
    } else {
        String::new()
    });
    t.xml_lang = Some(cp.language.clone());
    t.rotate = Some(cp.character_rotation);
    // Leading → line_height (pt). No explicit Auto state in the tspan
    // model, so always emit the value; identity-omission is a follow-up.
    t.line_height = Some(cp.leading);
    // Tracking (panel units: 1/1000 em) → letter_spacing (em); sub-4dp rounds to +0.0.
    let raw_ls = cp.tracking / 1000.0;
    t.letter_spacing = Some(if raw_ls.abs() < 0.00005 { 0.0 } else { raw_ls });
    // Baseline shift numeric (pt). Keep unreadable element shifts (4px/30%)
    // when numeric shift is 0 and super/sub are off (Item 271).
    if !cp.superscript && !cp.subscript
        && (cp.baseline_shift != 0.0
            || base.is_none_or(|b| is_known_baseline_shift(&b.baseline_shift)))
    {
        t.baseline_shift = Some(cp.baseline_shift);
    }
    // Anti-aliasing: "Sharp" (and empty) are the panel default; write
    // the mode name otherwise.
    if cp.anti_aliasing != "Sharp" && !cp.anti_aliasing.is_empty() {
        t.jas_aa_mode = Some(cp.anti_aliasing.clone());
    } else {
        t.jas_aa_mode = Some(String::new());
    }
    t
}


/// Apply `overrides` to the tspans covering the character range
/// `[char_start, char_end)`. Uses `split_range` to isolate the
/// targeted tspans, copies every `Some(...)` field from `overrides`
/// onto each one via `merge_tspan_overrides`, then calls `merge` to
/// collapse adjacent-equal tspans. Mirrors TSPAN.md's "Character
/// attribute writes (from panels)" algorithm (steps 1, 2, and 4;
/// step 3's identity-omission is a follow-up).
pub(crate) fn apply_overrides_to_tspan_range(
    tspans: &[crate::geometry::tspan::Tspan],
    char_start: usize,
    char_end: usize,
    overrides: &crate::geometry::tspan::Tspan,
) -> Vec<crate::geometry::tspan::Tspan> {
    apply_overrides_to_tspan_range_with_elem(
        tspans, char_start, char_end, overrides, None)
}

/// Same as [`apply_overrides_to_tspan_range`] but runs TSPAN.md's
/// identity-omission step when an `elem` is supplied: override fields
/// that match the parent's effective value are cleared before the
/// final `merge` so adjacent tspans can collapse freely.
pub(crate) fn apply_overrides_to_tspan_range_with_elem(
    tspans: &[crate::geometry::tspan::Tspan],
    char_start: usize,
    char_end: usize,
    overrides: &crate::geometry::tspan::Tspan,
    elem: Option<&crate::geometry::element::Element>,
) -> Vec<crate::geometry::tspan::Tspan> {
    use crate::geometry::tspan::{merge, merge_tspan_overrides, split_range};
    // An empty, inverted, or OVERRUNNING range passes through unchanged. The
    // range comes from the live edit session and the tspans from the
    // document, and `split_range` asserts on an overrun, so a document
    // shortened under a session panicked here (driven 2026-09-22).
    let total: usize = tspans.iter().map(|t| t.content.chars().count()).sum();
    if char_start >= char_end || char_end > total {
        return tspans.to_vec();
    }
    let (mut split, first, last) = split_range(tspans, char_start, char_end);
    if let (Some(f), Some(l)) = (first, last) {
        // Not a paragraph's marker inside the range: it is empty.
        for t in split[f..=l].iter_mut().filter(|t| !t.content.is_empty()) {
            merge_tspan_overrides(t, overrides);
            if let Some(e) = elem {
                crate::geometry::tspan::identity_omit_tspan(t, e);
            }
        }
        merge(&split)
    } else {
        split
    }
}

/// Build a `Tspan` override template from the Character panel state
/// that contains only the fields where the panel differs from the
/// currently-edited element. Returns `None` when everything matches.
///
/// Scope (Phase 3 MVP): font-family, font-size, font-weight,
/// font-style, text-decoration, text-transform, font-variant,
/// xml-lang, rotate. Complex attributes (baseline-shift with
/// super/sub, kerning modes, transform-based scales) aren't yet
/// supported as pending overrides and are left out of the template —
/// the panel still writes those to the element normally.
pub(crate) fn build_panel_pending_template(
    cp: &CharacterPanelState,
    elem: &crate::geometry::element::Element,
) -> Option<crate::geometry::tspan::Tspan> {
    use crate::geometry::element::Element;
    use crate::geometry::tspan::Tspan;
    let (elem_ff, elem_fs, elem_fw, elem_fst, elem_td, elem_tt, elem_fv,
         elem_xl, elem_rot, elem_lh_str, elem_ls_str, elem_bs_str,
         elem_aa_str) = match elem {
        Element::Text(t) => (
            &t.font_family, t.font_size, &t.font_weight, &t.font_style,
            &t.text_decoration, &t.text_transform, &t.font_variant,
            &t.xml_lang, &t.rotate,
            &t.line_height, &t.letter_spacing, &t.baseline_shift, &t.aa_mode,
        ),
        Element::TextPath(tp) => (
            &tp.font_family, tp.font_size, &tp.font_weight, &tp.font_style,
            &tp.text_decoration, &tp.text_transform, &tp.font_variant,
            &tp.xml_lang, &tp.rotate,
            &tp.line_height, &tp.letter_spacing, &tp.baseline_shift, &tp.aa_mode,
        ),
        _ => return None,
    };
    let mut t = Tspan::default_tspan();
    let mut any = false;
    if cp.font_family != *elem_ff {
        t.font_family = Some(cp.font_family.clone());
        any = true;
    }
    if (cp.font_size - elem_fs).abs() > 1e-6 {
        t.font_size = Some(cp.font_size);
        any = true;
    }
    if let Some((fw, fst)) = parse_style_name(&cp.style_name) {
        if fw != *elem_fw {
            t.font_weight = Some(fw);
            any = true;
        }
        if fst != *elem_fst {
            t.font_style = Some(fst);
            any = true;
        }
    }
    // text-decoration: preserve foreign element tokens (e.g. `overline`)
    // via `text_decoration_with_flags`, comparing sorted sets so "none" and
    // "" collapse while keeping token order on emit (Item 271).
    let panel_td_ordered: Vec<String> =
        text_decoration_with_flags(elem_td, cp.underline, cp.strikethrough)
            .split_whitespace()
            .filter(|tok| *tok != "none")
            .map(String::from)
            .collect();
    let mut panel_td = panel_td_ordered.clone();
    panel_td.sort();
    let elem_td_parsed: Vec<String> = {
        let mut v: Vec<String> = elem_td
            .split_whitespace()
            .filter(|tok| *tok != "none")
            .map(String::from)
            .collect();
        v.sort();
        v
    };
    if panel_td != elem_td_parsed {
        t.text_decoration = Some(panel_td_ordered);
        any = true;
    }
    // text-transform: preserve foreign values (e.g. `lowercase`/`capitalize`).
    let tt = if cp.all_caps {
        "uppercase"
    } else if elem_tt == "uppercase" {
        ""
    } else {
        elem_tt.as_str()
    };
    if tt != elem_tt.as_str() {
        t.text_transform = Some(tt.to_string());
        any = true;
    }
    // font-variant: preserve foreign values (e.g. `petite-caps`).
    let fv = if cp.small_caps && !cp.all_caps {
        "small-caps"
    } else if elem_fv == "small-caps" {
        ""
    } else {
        elem_fv.as_str()
    };
    if fv != elem_fv.as_str() {
        t.font_variant = Some(fv.to_string());
        any = true;
    }
    if cp.language != *elem_xl {
        t.xml_lang = Some(cp.language.clone());
        any = true;
    }
    // Character rotation: f64 on the panel, string on the element.
    let rot_str = if cp.character_rotation == 0.0 {
        String::new()
    } else {
        fmt_num(cp.character_rotation)
    };
    if rot_str != *elem_rot {
        t.rotate = if cp.character_rotation == 0.0 {
            None
        } else {
            Some(cp.character_rotation)
        };
        if t.rotate.is_some() { any = true; }
    }
    // Leading → line_height. Element stores as a CSS length string
    // ("14.4pt") or empty; empty means "Auto" (120% of font_size).
    let elem_lh = parse_pt(elem_lh_str).unwrap_or(elem_fs * 1.2);
    if (cp.leading - elem_lh).abs() > 1e-6 {
        t.line_height = Some(cp.leading);
        any = true;
    }
    // Tracking → letter_spacing. Leave untouched element letter-spacing alone
    // (including sub-4dp values like 0.00004em on unrelated presses); when the
    // panel value differs, clamp sub-4dp values to +0.0 (Item 269/271).
    let elem_tracking = parse_em_as_thousandths(elem_ls_str).unwrap_or(0.0);
    if (cp.tracking - elem_tracking).abs() > 1e-6 {
        let raw_ls = cp.tracking / 1000.0;
        let panel_ls = if raw_ls.abs() < 0.00005 { 0.0 } else { raw_ls };
        let elem_ls = elem_tracking / 1000.0;
        if (panel_ls - elem_ls).abs() > 1e-9 {
            t.letter_spacing = Some(panel_ls);
            any = true;
        }
    }
    // Baseline shift numeric. Preserve unreadable element shifts (4px/30%)
    // when numeric shift is 0 and super/sub are off (Item 271).
    if !cp.superscript && !cp.subscript
        && (cp.baseline_shift != 0.0 || is_known_baseline_shift(elem_bs_str))
    {
        let elem_bs = parse_pt(elem_bs_str).unwrap_or(0.0);
        if (cp.baseline_shift - elem_bs).abs() > 1e-6 {
            t.baseline_shift = Some(cp.baseline_shift);
            any = true;
        }
    }
    // Anti-aliasing → jas_aa_mode. "Sharp" and empty both round-trip
    // to an empty element attribute.
    let aa = if cp.anti_aliasing == "Sharp" || cp.anti_aliasing.is_empty() {
        String::new()
    } else {
        cp.anti_aliasing.clone()
    };
    if aa != *elem_aa_str {
        t.jas_aa_mode = Some(aa);
        any = true;
    }
    if any { Some(t) } else { None }
}


// ⭐ ROW DU: `parse_pt` / `parse_em_as_thousandths` now live in
// `geometry::tspan` beside `identity_omit_tspan`, which needs them and must
// build off the web. Re-exported here so every existing
// `app_state::parse_pt` call site keeps resolving.
pub(crate) use crate::geometry::tspan::{parse_em_as_thousandths, parse_pt};


// Moved to the shared host with `character_host::live_values`, its one
// derivation reader; re-exported so the existing call sites keep resolving.
pub(crate) use crate::interpreter::character_host::format_style_name;



#[cfg(test)]
mod opacity_panel_state_tests {
    use super::*;
    use crate::geometry::element::BlendMode;

    #[test]
    fn default_blend_mode_is_normal() {
        let s = OpacityPanelState::default();
        assert_eq!(s.blend_mode, BlendMode::Normal);
    }

    #[test]
    fn default_opacity_is_100() {
        let s = OpacityPanelState::default();
        assert_eq!(s.opacity, 100.0);
    }

    #[test]
    fn default_thumbnails_hidden_false_options_shown_false() {
        let s = OpacityPanelState::default();
        assert!(!s.thumbnails_hidden);
        assert!(!s.options_shown);
    }

    #[test]
    fn default_new_masks_clipping_true() {
        let s = OpacityPanelState::default();
        assert!(s.new_masks_clipping);
    }

    #[test]
    fn default_new_masks_inverted_false() {
        let s = OpacityPanelState::default();
        assert!(!s.new_masks_inverted);
    }
}

#[cfg(test)]
mod editing_target_tests {
    use super::*;

    #[test]
    fn model_defaults_to_content_editing_target() {
        // Default editing target is the document's normal content —
        // mask-editing mode is entered explicitly via the
        // MASK_PREVIEW click. OPACITY.md §Preview interactions.
        let t = TabState::new();
        assert_eq!(t.model.editing_target, EditingTarget::Content);
    }

    #[test]
    fn editing_target_enter_and_exit_mask_mode() {
        let mut t = TabState::new();
        t.model.editing_target = EditingTarget::Mask(vec![0, 2, 1]);
        match &t.model.editing_target {
            EditingTarget::Mask(p) => assert_eq!(p, &vec![0, 2, 1]),
            _ => panic!("expected Mask"),
        }
        t.model.editing_target = EditingTarget::Content;
        assert_eq!(t.model.editing_target, EditingTarget::Content);
    }

    #[test]
    fn model_defaults_to_no_mask_isolation() {
        // Mask-isolation is entered explicitly via
        // Alt/Option-clicking MASK_PREVIEW. OPACITY.md §Preview
        // interactions.
        let t = TabState::new();
        assert!(t.model.mask_isolation_path.is_none());
    }

    #[test]
    fn mask_isolation_round_trips() {
        let mut t = TabState::new();
        t.model.mask_isolation_path = Some(vec![0, 3]);
        assert_eq!(t.model.mask_isolation_path, Some(vec![0, 3]));
        t.model.mask_isolation_path = None;
        assert!(t.model.mask_isolation_path.is_none());
    }
}

#[cfg(test)]
mod pending_override_tests {
    use super::*;
    use crate::geometry::element::Element;

    // ── build_panel_pending_template direct tests ──────────

    #[test]
    fn template_empty_when_panel_matches_element() {
        // Align the panel defaults to the element's defaults first,
        // then verify no diff. The empty element has font_size=16 with
        // line_height="" (auto = 120% → 19.2pt) and blank letter-
        // spacing / baseline-shift / aa-mode.
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        let mut cp = CharacterPanelState::default();
        cp.font_size = t.font_size;
        cp.font_family = t.font_family.clone();
        cp.language = t.xml_lang.clone();
        cp.leading = t.font_size * 1.2;  // matches the auto default
        cp.tracking = 0.0;
        cp.baseline_shift = 0.0;
        cp.anti_aliasing = "Sharp".into();
        let tpl = build_panel_pending_template(&cp, &Element::Text(t));
        assert!(tpl.is_none());
    }

    #[test]
    fn template_bold_sets_font_weight_only() {
        let mut cp = CharacterPanelState::default();
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        cp.font_size = t.font_size;
        cp.font_family = t.font_family.clone();
        cp.language = t.xml_lang.clone();
        cp.style_name = "Bold".into();
        let tpl = build_panel_pending_template(&cp, &Element::Text(t)).unwrap();
        assert_eq!(tpl.font_weight.as_deref(), Some("bold"));
        // Regular element's font_style is "normal" and Bold parses to
        // ("bold", "normal") — so font_style doesn't differ and is omitted.
        assert!(tpl.font_style.is_none());
        assert!(tpl.font_family.is_none());
        assert!(tpl.font_size.is_none());
    }

    #[test]
    fn template_font_size_differs() {
        let mut cp = CharacterPanelState::default();
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        cp.font_family = t.font_family.clone();
        cp.font_size = 24.0;  // element has 16
        let tpl = build_panel_pending_template(&cp, &Element::Text(t)).unwrap();
        assert_eq!(tpl.font_size, Some(24.0));
    }

    #[test]
    fn template_text_decoration_underline_flag() {
        let mut cp = CharacterPanelState::default();
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        cp.font_size = t.font_size;
        cp.font_family = t.font_family.clone();
        cp.language = t.xml_lang.clone();
        cp.underline = true;
        let tpl = build_panel_pending_template(&cp, &Element::Text(t)).unwrap();
        assert_eq!(tpl.text_decoration, Some(vec!["underline".to_string()]));
    }

    #[test]
    fn template_all_caps_sets_text_transform() {
        let mut cp = CharacterPanelState::default();
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        cp.font_size = t.font_size;
        cp.font_family = t.font_family.clone();
        cp.language = t.xml_lang.clone();
        cp.all_caps = true;
        let tpl = build_panel_pending_template(&cp, &Element::Text(t)).unwrap();
        assert_eq!(tpl.text_transform.as_deref(), Some("uppercase"));
    }

    // ── full-override template for range writes ──────────────

    #[test]
    fn full_overrides_sets_every_scope_field() {
        let mut cp = CharacterPanelState::default();
        cp.style_name = "Bold".into();
        cp.all_caps = true;
        cp.underline = true;
        let t = build_panel_full_overrides(&cp);
        assert_eq!(t.font_family.as_deref(), Some("sans-serif"));
        assert_eq!(t.font_size, Some(12.0));
        assert_eq!(t.font_weight.as_deref(), Some("bold"));
        assert_eq!(t.font_style.as_deref(), Some("normal"));
        assert_eq!(t.text_transform.as_deref(), Some("uppercase"));
        assert_eq!(t.text_decoration.as_ref().unwrap(), &vec!["underline".to_string()]);
        // Complex attrs are part of the template now too.
        assert!(t.line_height.is_some());
        assert!(t.letter_spacing.is_some());
        assert!(t.baseline_shift.is_some());
        assert!(t.jas_aa_mode.is_some());
    }

    #[test]
    fn template_leading_differs_from_auto() {
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        let mut cp = CharacterPanelState::default();
        cp.font_size = t.font_size;
        cp.font_family = t.font_family.clone();
        cp.language = t.xml_lang.clone();
        cp.leading = t.font_size * 2.0;  // 2x = non-auto leading
        let tpl = build_panel_pending_template(&cp, &Element::Text(t)).unwrap();
        assert_eq!(tpl.line_height, Some(cp.leading));
    }

    #[test]
    fn template_tracking_differs_from_zero() {
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        let mut cp = CharacterPanelState::default();
        cp.font_size = t.font_size;
        cp.font_family = t.font_family.clone();
        cp.language = t.xml_lang.clone();
        cp.leading = t.font_size * 1.2;
        cp.tracking = 50.0;  // 50/1000 = 0.05 em
        let tpl = build_panel_pending_template(&cp, &Element::Text(t)).unwrap();
        assert!((tpl.letter_spacing.unwrap() - 0.05).abs() < 1e-9);
    }

    #[test]
    fn template_baseline_shift_numeric_differs() {
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        let mut cp = CharacterPanelState::default();
        cp.font_size = t.font_size;
        cp.font_family = t.font_family.clone();
        cp.language = t.xml_lang.clone();
        cp.leading = t.font_size * 1.2;
        cp.baseline_shift = 3.0;
        let tpl = build_panel_pending_template(&cp, &Element::Text(t)).unwrap();
        assert_eq!(tpl.baseline_shift, Some(3.0));
    }

    #[test]
    fn template_baseline_shift_numeric_skipped_when_super_on() {
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        let mut cp = CharacterPanelState::default();
        cp.font_size = t.font_size;
        cp.font_family = t.font_family.clone();
        cp.language = t.xml_lang.clone();
        cp.leading = t.font_size * 1.2;
        cp.superscript = true;
        cp.baseline_shift = 3.0;  // ignored when super is on
        let tpl = build_panel_pending_template(&cp, &Element::Text(t));
        // Super/sub are still element-level; the tspan template
        // should not carry baseline_shift in this case.
        if let Some(t) = tpl {
            assert!(t.baseline_shift.is_none());
        }
    }

    #[test]
    fn template_anti_aliasing_differs_from_sharp() {
        let t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        let mut cp = CharacterPanelState::default();
        cp.font_size = t.font_size;
        cp.font_family = t.font_family.clone();
        cp.language = t.xml_lang.clone();
        cp.leading = t.font_size * 1.2;
        cp.anti_aliasing = "Smooth".into();
        let tpl = build_panel_pending_template(&cp, &Element::Text(t)).unwrap();
        assert_eq!(tpl.jas_aa_mode.as_deref(), Some("Smooth"));
    }

    #[test]
    fn full_overrides_regular_style_forces_normal_not_none() {
        // The key distinction from the pending template: clicking
        // Regular on a bold range must emit Some("normal") so the
        // range's bold override gets replaced, not skipped.
        let mut cp = CharacterPanelState::default();
        cp.style_name = "Regular".into();
        let t = build_panel_full_overrides(&cp);
        assert_eq!(t.font_weight.as_deref(), Some("normal"));
        assert_eq!(t.font_style.as_deref(), Some("normal"));
    }

    // ── apply_overrides_to_tspan_range ───────────────────────

    #[test]
    fn apply_overrides_to_range_bolds_partial_word() {
        use crate::geometry::tspan::Tspan;
        let base = vec![Tspan { content: "hello".into(), ..Tspan::default_tspan() }];
        let mut cp = CharacterPanelState::default();
        cp.style_name = "Bold".into();
        let overrides = build_panel_full_overrides(&cp);
        // Apply Bold to "ell" (chars [1..4)).
        let out = apply_overrides_to_tspan_range(&base, 1, 4, &overrides);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].content, "h");
        assert_eq!(out[1].content, "ell");
        assert_eq!(out[1].font_weight.as_deref(), Some("bold"));
        assert_eq!(out[2].content, "o");
        assert!(out[2].font_weight.as_deref() != Some("bold"));
    }

    /// Letters of two paragraphs made bold together: the marker between them
    /// is no letter, and takes nothing.
    #[test]
    fn a_range_over_two_paragraphs_leaves_the_marker_between_alone() {
        use crate::geometry::tspan::Tspan;
        let marker = |id| Tspan { id, jas_role: Some("paragraph".into()), text_align: Some("center".into()), ..Tspan::default_tspan() };
        let body = |id, letters: &str| Tspan { id, content: letters.into(), ..Tspan::default_tspan() };
        let base = vec![marker(0), body(1, "one"), marker(2), body(3, "two")];
        let bold = Tspan { font_weight: Some("bold".into()), ..Tspan::default_tspan() };
        let out = apply_overrides_to_tspan_range(&base, 2, 5, &bold);
        let seen: Vec<_> = out.iter().map(|t| (t.content.as_str(), t.jas_role.is_some(), t.font_weight.is_some())).collect();
        assert_eq!(seen, [
            ("", true, false), ("on", false, false), ("e", false, true),
            ("", true, false), ("tw", false, true), ("o", false, false),
        ]);
    }

    #[test]
    fn apply_overrides_to_empty_range_is_passthrough() {
        use crate::geometry::tspan::Tspan;
        let base = vec![Tspan { content: "hello".into(), ..Tspan::default_tspan() }];
        let overrides = Tspan { font_weight: Some("bold".into()),
                                ..Tspan::default_tspan() };
        let out = apply_overrides_to_tspan_range(&base, 2, 2, &overrides);
        assert_eq!(out, base);
    }

    /// A range that runs PAST the content passes through unchanged, as an
    /// empty or inverted one does. The range comes from the live edit
    /// session and the tspans from the document; if the document's text is
    /// shortened under a session, `split_range` would assert. Driven
    /// 2026-09-22 through a real Type session: a panel write PANICKED at
    /// `tspan.rs:686`. Twin: Swift
    /// `applyOverridesToARangePastTheContentIsPassthrough`.
    #[test]
    fn apply_overrides_to_a_range_past_the_content_is_passthrough() {
        use crate::geometry::tspan::Tspan;
        let base = vec![Tspan { content: "hi".into(), ..Tspan::default_tspan() }];
        let overrides = Tspan { font_weight: Some("bold".into()),
                                ..Tspan::default_tspan() };
        let out = apply_overrides_to_tspan_range(&base, 1, 5, &overrides);
        assert_eq!(out, base);
    }

    #[test]
    fn apply_overrides_to_range_merges_adjacent_equal() {
        use crate::geometry::tspan::Tspan;
        // Two adjacent plain tspans become one bold tspan after the
        // merge step collapses the adjacent-equal pair.
        let base = vec![
            Tspan { content: "foo".into(), ..Tspan::default_tspan() },
            Tspan { id: 1, content: "bar".into(), ..Tspan::default_tspan() },
        ];
        let overrides = Tspan { font_weight: Some("bold".into()),
                                ..Tspan::default_tspan() };
        let out = apply_overrides_to_tspan_range(&base, 0, 6, &overrides);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].content, "foobar");
        assert_eq!(out[0].font_weight.as_deref(), Some("bold"));
    }

    // ── identity-omission ────────────────────────────────────────

    #[test]
    fn identity_omit_clears_font_weight_matching_element() {
        use crate::geometry::tspan::Tspan;
        let mut t = Tspan {
            content: "X".into(),
            font_weight: Some("normal".into()),
            ..Tspan::default_tspan()
        };
        let elem = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        // empty_text_elem has font_weight="normal", so the tspan's
        // Some("normal") is redundant → should be cleared.
        crate::geometry::tspan::identity_omit_tspan(&mut t, &Element::Text(elem));
        assert!(t.font_weight.is_none());
    }

    #[test]
    fn identity_omit_keeps_font_weight_differing_from_element() {
        use crate::geometry::tspan::Tspan;
        let mut t = Tspan {
            content: "X".into(),
            font_weight: Some("bold".into()),
            ..Tspan::default_tspan()
        };
        let elem = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        crate::geometry::tspan::identity_omit_tspan(&mut t, &Element::Text(elem));
        assert_eq!(t.font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn identity_omit_clears_line_height_matching_auto_default() {
        use crate::geometry::tspan::Tspan;
        let mut t = Tspan {
            content: "X".into(),
            // Element's empty line_height = Auto = 120% of font_size (16 by default).
            line_height: Some(19.2),
            ..Tspan::default_tspan()
        };
        let elem = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        crate::geometry::tspan::identity_omit_tspan(&mut t, &Element::Text(elem));
        assert!(t.line_height.is_none());
    }

    #[test]
    fn identity_omit_clears_text_decoration_empty_matching_none() {
        use crate::geometry::tspan::Tspan;
        let mut t = Tspan {
            content: "X".into(),
            text_decoration: Some(vec![]),
            ..Tspan::default_tspan()
        };
        // Element text_decoration starts as "none" string.
        let elem = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        crate::geometry::tspan::identity_omit_tspan(&mut t, &Element::Text(elem));
        assert!(t.text_decoration.is_none());
    }

    #[test]
    fn identity_omit_end_to_end_per_range_write() {
        // Apply font_weight="normal" to a range in an element whose
        // element-level font_weight is already "normal". After the
        // per-range write, the range should have no override — the
        // merge pass can collapse everything back into one tspan.
        use crate::geometry::tspan::Tspan;
        let base = vec![
            Tspan { content: "foo".into(), font_weight: Some("bold".into()),
                    ..Tspan::default_tspan() },
        ];
        let overrides = Tspan {
            font_weight: Some("normal".into()),
            ..Tspan::default_tspan()
        };
        let elem = Element::Text(
            crate::tools::text_edit::empty_text_elem(0.0, 0.0, 0.0, 0.0));
        let out = apply_overrides_to_tspan_range_with_elem(
            &base, 0, 3, &overrides, Some(&elem));
        // After identity-omission, the Some("normal") matches the
        // element's "normal" → cleared. Then merge collapses.
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].content, "foo");
        assert!(out[0].font_weight.is_none());
    }
}

#[cfg(test)]
mod align_panel_state_tests {
    use super::*;

    #[test]
    fn align_panel_state_defaults_match_spec() {
        let s = AlignPanelState::default();
        assert_eq!(s.align_to, AlignTo::Selection);
        assert_eq!(s.distribute_spacing, 0.0);
        assert!(!s.use_preview_bounds);
    }

    #[test]
    fn align_to_round_trip_string() {
        for mode in [AlignTo::Selection, AlignTo::Artboard, AlignTo::KeyObject] {
            let s = mode.as_str();
            assert_eq!(AlignTo::from_str(s), Some(mode));
        }
    }

    #[test]
    fn align_to_from_str_rejects_unknown() {
        assert_eq!(AlignTo::from_str("bogus"), None);
        assert_eq!(AlignTo::from_str(""), None);
    }

    #[test]
    fn align_to_as_str_values_match_yaml_enum() {
        assert_eq!(AlignTo::Selection.as_str(), "selection");
        assert_eq!(AlignTo::Artboard.as_str(), "artboard");
        assert_eq!(AlignTo::KeyObject.as_str(), "key_object");
    }

    #[test]
    fn app_state_default_includes_align_panel_with_defaults() {
        let st = AppState::new();
        assert_eq!(st.align_panel.align_to, AlignTo::Selection);
        assert!(st.align_key().is_none());
        assert_eq!(st.align_panel.distribute_spacing, 0.0);
        assert!(!st.align_panel.use_preview_bounds);
    }

    /// Row 838, HAND_TOOL.md "Spacebar pass-through": the Mac's `SpaceHandTests`.
    #[test]
    fn space_lends_the_hand_and_gives_the_tool_back_once() {
        let mut st = AppState::new();
        st.set_tool(ToolKind::Pen);
        assert!(!st.give_back_space_tool(), "nothing is lent");
        assert_eq!(st.active_tool, ToolKind::Pen);
        st.lend_hand_to_space();
        assert_eq!(st.active_tool, ToolKind::Hand);
        st.lend_hand_to_space();
        assert!(st.give_back_space_tool(), "a key held down says itself again");
        assert_eq!(st.active_tool, ToolKind::Pen);
        assert!(!st.give_back_space_tool(), "once");
        st.set_tool(ToolKind::Rect);
        st.lend_hand_to_space();
        assert!(st.give_back_space_tool());
        assert_eq!(st.active_tool, ToolKind::Rect, "the tool of now, not the one of then");
        st.lend_hand_to_space();
        st.set_tool(ToolKind::Pen);
        st.lend_hand_to_space();
        assert!(st.give_back_space_tool());
        assert_eq!(st.active_tool, ToolKind::Rect, "another tool chosen while Space is down is not the one before it");
        st.set_tool(ToolKind::Hand);
        st.lend_hand_to_space();
        assert!(!st.give_back_space_tool(), "the Hand was chosen, so it stays");
        assert_eq!(st.active_tool, ToolKind::Hand);
    }

    #[test]
    fn reset_align_panel_restores_all_defaults() {
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(super::TabState::new());
            st.active_tab = 0;
        }
        st.align_panel.align_to = AlignTo::KeyObject;
        st.set_align_key(Some(vec![0, 1]));
        assert_eq!(st.align_key(), Some(vec![0, 1]));
        st.align_panel.distribute_spacing = 12.0;
        st.align_panel.use_preview_bounds = true;
        st.reset_align_panel();
        assert_eq!(st.align_panel.align_to, AlignTo::Selection);
        assert!(st.align_key().is_none());
        assert_eq!(st.align_panel.distribute_spacing, 0.0);
        assert!(!st.align_panel.use_preview_bounds);
    }

    // ── apply_align_operation end-to-end ─────────────────────
    // Build a minimal document with selected rects, call
    // apply_align_operation, and verify each element's transform
    // carries the expected translation.

    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{Element, RectElem, CommonProps, Color, Fill, Transform};

    fn make_rect(x: f64, y: f64, w: f64, h: f64) -> Element {
        Element::Rect(RectElem {
            x, y, width: w, height: h, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })
    }

    fn state_with_three_rects(rects: Vec<Element>, selected: Vec<Vec<usize>>) -> AppState {
        use crate::geometry::element::LayerElem;
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(super::TabState::new());
            st.active_tab = 0;
        }
        let layer = Element::Layer(LayerElem {
            children: rects.into_iter().map(std::rc::Rc::new).collect(),
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps {
                name: Some("L".into()),
                ..Default::default()
            },
            color: None,
        });
        let selection: Vec<ElementSelection> = selected.into_iter()
            .map(ElementSelection::all)
            .collect();
        let doc = Document { layers: vec![layer], selected_layer: 0, selection, ..Document::default() };
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        // These tests pass screen coordinates equal to document
        // coordinates, so pin an identity view transform. The document
        // write otherwise applies fit-to-artboard centering (a non-zero
        // view_offset), which would shift the hit-test off the rects.
        st.tabs[st.active_tab].model.zoom_level = 1.0;
        st.tabs[st.active_tab].model.view_offset_x = 0.0;
        st.tabs[st.active_tab].model.view_offset_y = 0.0;
        st
    }

    fn transform_at(st: &AppState, path: Vec<usize>) -> Transform {
        st.tabs[st.active_tab].model.document()
            .get_element(&path)
            .and_then(|e| e.common().transform)
            .unwrap_or_default()
    }

    fn rect_x_at(st: &AppState, path: Vec<usize>) -> f64 {
        match st.tabs[st.active_tab].model.document().get_element(&path) {
            Some(Element::Rect(r)) => r.x,
            _ => panic!("expected rect at {path:?}"),
        }
    }

    #[test]
    fn apply_align_left_translates_non_extremal_rects() {
        // Three rects at x = 10, 30, 60. Selection bbox min-x = 10.
        // After align_left: every rect's left edge sits at x = 10.
        let rects = vec![
            make_rect(10.0, 0.0, 10.0, 10.0),
            make_rect(30.0, 0.0, 10.0, 10.0),
            make_rect(60.0, 0.0, 10.0, 10.0),
        ];
        let mut st = state_with_three_rects(
            rects,
            vec![vec![0, 0], vec![0, 1], vec![0, 2]],
        );
        st.apply_align_operation("align_left");
        assert_eq!(rect_x_at(&st, vec![0, 0]), 10.0);
        assert_eq!(rect_x_at(&st, vec![0, 1]), 10.0);
        assert_eq!(rect_x_at(&st, vec![0, 2]), 10.0);
        // Translation is baked into coords; transform stays identity
        // so hit-test and the selection overlay agree with the
        // rendered position.
        assert_eq!(transform_at(&st, vec![0, 1]), Transform::IDENTITY);
        assert_eq!(transform_at(&st, vec![0, 2]), Transform::IDENTITY);
    }

    #[test]
    fn apply_align_operation_no_op_when_fewer_than_two_selected() {
        let rects = vec![
            make_rect(0.0, 0.0, 10.0, 10.0),
            make_rect(100.0, 0.0, 10.0, 10.0),
        ];
        let mut st = state_with_three_rects(rects, vec![vec![0, 0]]);
        st.apply_align_operation("align_left");
        // Both elements still have identity transforms.
        assert_eq!(transform_at(&st, vec![0, 0]), Transform::IDENTITY);
        assert_eq!(transform_at(&st, vec![0, 1]), Transform::IDENTITY);
    }

    #[test]
    fn apply_align_operation_unknown_op_does_nothing() {
        let rects = vec![
            make_rect(0.0, 0.0, 10.0, 10.0),
            make_rect(50.0, 0.0, 10.0, 10.0),
        ];
        let mut st = state_with_three_rects(
            rects,
            vec![vec![0, 0], vec![0, 1]],
        );
        st.apply_align_operation("not_a_real_op");
        assert_eq!(transform_at(&st, vec![0, 0]), Transform::IDENTITY);
        assert_eq!(transform_at(&st, vec![0, 1]), Transform::IDENTITY);
    }

    // ── Canvas click intercept for key-object designation ────

    #[test]
    fn try_designate_returns_false_when_not_in_key_object_mode() {
        let rects = vec![
            make_rect(0.0, 0.0, 50.0, 50.0),
            make_rect(100.0, 0.0, 50.0, 50.0),
        ];
        let mut st = state_with_three_rects(
            rects,
            vec![vec![0, 0], vec![0, 1]],
        );
        // Align To defaults to Selection, so intercept must not fire.
        assert!(!st.try_designate_align_key_object(25.0, 25.0));
        assert!(st.align_key().is_none());
    }

    #[test]
    fn try_designate_sets_key_on_hit_in_key_mode() {
        let rects = vec![
            make_rect(0.0, 0.0, 50.0, 50.0),
            make_rect(100.0, 0.0, 50.0, 50.0),
        ];
        let mut st = state_with_three_rects(
            rects,
            vec![vec![0, 0], vec![0, 1]],
        );
        st.align_panel.align_to = AlignTo::KeyObject;
        let consumed = st.try_designate_align_key_object(25.0, 25.0);
        assert!(consumed);
        assert_eq!(st.align_key(), Some(vec![0, 0]));
    }

    #[test]
    fn try_designate_second_click_on_same_element_clears_key() {
        let rects = vec![
            make_rect(0.0, 0.0, 50.0, 50.0),
            make_rect(100.0, 0.0, 50.0, 50.0),
        ];
        let mut st = state_with_three_rects(
            rects,
            vec![vec![0, 0], vec![0, 1]],
        );
        st.align_panel.align_to = AlignTo::KeyObject;
        st.try_designate_align_key_object(25.0, 25.0);
        st.try_designate_align_key_object(25.0, 25.0);
        assert!(st.align_key().is_none());
    }

    #[test]
    fn try_designate_click_outside_selection_clears_key() {
        let rects = vec![
            make_rect(0.0, 0.0, 50.0, 50.0),
            make_rect(100.0, 0.0, 50.0, 50.0),
        ];
        let mut st = state_with_three_rects(
            rects,
            vec![vec![0, 0], vec![0, 1]],
        );
        st.align_panel.align_to = AlignTo::KeyObject;
        st.set_align_key(Some(vec![0, 0]));
        // Click far off any selected rect.
        assert!(st.try_designate_align_key_object(500.0, 500.0));
        assert!(st.align_key().is_none());
    }

    #[test]
    fn try_designate_click_on_different_selected_element_swaps_key() {
        let rects = vec![
            make_rect(0.0, 0.0, 50.0, 50.0),
            make_rect(100.0, 0.0, 50.0, 50.0),
        ];
        let mut st = state_with_three_rects(
            rects,
            vec![vec![0, 0], vec![0, 1]],
        );
        st.align_panel.align_to = AlignTo::KeyObject;
        st.set_align_key(Some(vec![0, 0]));
        // Click on the second rect.
        st.try_designate_align_key_object(125.0, 25.0);
        assert_eq!(st.align_key(), Some(vec![0, 1]));
    }

    // The web method hands the align host every field it reads. Each arm
    // below fails if one field is dropped on the way (the host's own tests
    // cannot see this, because they build the input themselves).

    #[test]
    fn apply_align_operation_passes_the_preview_flag() {
        // Left edges both at 10; only the second is stroked (10 wide), so
        // its PREVIEW left edge is 5. Geometric: nothing moves. Preview: the
        // first rect moves to 5.
        use crate::geometry::element::Stroke;
        let mut stroked = make_rect(10.0, 20.0, 10.0, 10.0);
        if let Element::Rect(ref mut r) = stroked {
            r.stroke = Some(Stroke::new(Color::BLACK, 10.0));
        }
        let rects = vec![make_rect(10.0, 0.0, 10.0, 10.0), stroked];
        let mut st = state_with_three_rects(rects, vec![vec![0, 0], vec![0, 1]]);
        st.align_panel.use_preview_bounds = true;
        st.apply_align_operation("align_left");
        assert_eq!(rect_x_at(&st, vec![0, 0]), 5.0);
        assert_eq!(rect_x_at(&st, vec![0, 1]), 10.0);
    }

    #[test]
    fn apply_align_operation_passes_the_artboard_target_and_selection() {
        use crate::document::artboard::Artboard;
        let rects = vec![make_rect(50.0, 0.0, 10.0, 10.0), make_rect(70.0, 0.0, 10.0, 10.0)];
        let mut st = state_with_three_rects(rects, vec![vec![0, 0], vec![0, 1]]);
        let mut doc = st.tabs[st.active_tab].model.document().clone();
        let board = |id: &str, x: f64| {
            let mut a = Artboard::default_with_id(id.to_string());
            a.x = x;
            a.y = 0.0;
            a.width = 100.0;
            a.height = 100.0;
            a
        };
        doc.artboards = vec![board("aaa", 0.0), board("bbb", 200.0)];
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        st.align_panel.align_to = AlignTo::Artboard;
        st.panel_selections_mut().unwrap().artboards = vec!["bbb".into()];
        st.apply_align_operation("align_left");
        // Selection mode would give 50; the first artboard would give 0.
        assert_eq!(rect_x_at(&st, vec![0, 0]), 200.0);
        assert_eq!(rect_x_at(&st, vec![0, 1]), 200.0);
    }

    #[test]
    fn apply_align_operation_passes_the_key_object_and_the_gap() {
        // Key = the first rect (10..20), explicit gap 5: 10, 25, 40.
        // Without the key the gap is ignored (average mode: 10, 55, 100);
        // without the gap the rects abut (10, 20, 30).
        let rects = vec![
            make_rect(10.0, 0.0, 10.0, 10.0),
            make_rect(40.0, 0.0, 10.0, 10.0),
            make_rect(100.0, 0.0, 10.0, 10.0),
        ];
        let mut st = state_with_three_rects(
            rects, vec![vec![0, 0], vec![0, 1], vec![0, 2]]);
        st.align_panel.align_to = AlignTo::KeyObject;
        st.set_align_key(Some(vec![0, 0]));
        st.align_panel.distribute_spacing = 5.0;
        st.apply_align_operation("distribute_horizontal_spacing");
        assert_eq!(rect_x_at(&st, vec![0, 0]), 10.0);
        assert_eq!(rect_x_at(&st, vec![0, 1]), 25.0);
        assert_eq!(rect_x_at(&st, vec![0, 2]), 40.0);
    }

    #[test]
    fn apply_align_operation_uses_preview_bounds_when_set() {
        // Two stroked lines at x = 0 and 100 (width 1pt stroke
        // inflates preview bounds by 0.5 on each side).
        // ⚠️ Both strokes are equal, so geometric bounds give the SAME −100
        // delta: this runs the preview path and cannot tell it from the
        // geometric one. The next test is the one that fails if the flag
        // is dropped.
        use crate::geometry::element::{LineElem, Stroke};
        let rects = vec![
            Element::Line(LineElem {
                x1: 0.0, y1: 5.0, x2: 0.0, y2: 15.0,
                stroke: Some(Stroke::new(Color::BLACK, 1.0)),
                width_points: Vec::new(),
                common: CommonProps::default(),
                            stroke_gradient: None,
            }),
            Element::Line(LineElem {
                x1: 100.0, y1: 5.0, x2: 100.0, y2: 15.0,
                stroke: Some(Stroke::new(Color::BLACK, 1.0)),
                width_points: Vec::new(),
                common: CommonProps::default(),
                            stroke_gradient: None,
            }),
        ];
        let mut st = state_with_three_rects(
            rects,
            vec![vec![0, 0], vec![0, 1]],
        );
        st.align_panel.use_preview_bounds = true;
        st.apply_align_operation("align_left");
        // With preview bounds, the selection's left edge is −0.5
        // (half the stroke width). Line at x=100 has preview left
        // 99.5, so the translation delta is −0.5 − 99.5 = −100.
        // The translation is baked into coords (transform stays
        // identity), so x1/x2 of line[1] both shift by −100.
        let line = match st.tabs[st.active_tab].model.document().get_element(&vec![0, 1]) {
            Some(Element::Line(l)) => l.clone(),
            _ => panic!("expected line at [0,1]"),
        };
        assert_eq!(line.x1, 0.0);
        assert_eq!(line.x2, 0.0);
        assert_eq!(transform_at(&st, vec![0, 1]), Transform::IDENTITY);
    }

    fn tab_with_rects(st: &mut AppState, rects: Vec<Element>, selected: Vec<Vec<usize>>) {
        use crate::geometry::element::LayerElem;
        let mut tab = super::TabState::new();
        let layer = Element::Layer(LayerElem {
            children: rects.into_iter().map(std::rc::Rc::new).collect(),
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps {
                name: Some("L".into()),
                ..Default::default()
            },
            color: None,
        });
        let selection: Vec<ElementSelection> = selected.into_iter()
            .map(ElementSelection::all)
            .collect();
        let doc = Document { layers: vec![layer], selected_layer: 0, selection, ..Document::default() };
        tab.model.set_document_for_test(doc);
        tab.model.zoom_level = 1.0;
        tab.model.view_offset_x = 0.0;
        tab.model.view_offset_y = 0.0;
        st.tabs.push(tab);
    }

    fn key_in_a_then_b_shown() -> AppState {
        let mut st = state_with_three_rects(
            vec![
                make_rect(0.0, 0.0, 50.0, 50.0),
                make_rect(100.0, 0.0, 50.0, 50.0),
            ],
            vec![vec![0, 0], vec![0, 1]],
        );
        st.align_panel.align_to = AlignTo::KeyObject;
        assert!(st.try_designate_align_key_object(125.0, 25.0));
        assert_eq!(st.align_key(), Some(vec![0, 1]));
        tab_with_rects(
            &mut st,
            vec![
                make_rect(0.0, 0.0, 50.0, 50.0),
                make_rect(300.0, 0.0, 50.0, 50.0),
            ],
            vec![vec![0, 0], vec![0, 1]],
        );
        st.active_tab = 1;
        st
    }

    #[test]
    fn a_key_designated_in_one_tab_does_not_act_in_another() {
        let mut st = key_in_a_then_b_shown();
        assert_eq!(st.align_key(), None);
        st.apply_align_operation("align_left");
        assert_eq!(rect_x_at(&st, vec![0, 0]), 0.0);
        assert_eq!(rect_x_at(&st, vec![0, 1]), 300.0);
    }

    #[test]
    fn a_return_to_the_tab_restores_its_key() {
        let mut st = key_in_a_then_b_shown();
        st.active_tab = 0;
        assert_eq!(st.align_key(), Some(vec![0, 1]));
    }

    #[test]
    fn a_hide_clears_the_key_with_no_canvas_press() {
        let mut st = state_with_three_rects(
            vec![
                make_rect(0.0, 0.0, 50.0, 50.0),
                make_rect(100.0, 0.0, 50.0, 50.0),
            ],
            vec![vec![0, 0], vec![0, 1]],
        );
        st.align_panel.align_to = AlignTo::KeyObject;
        assert!(st.try_designate_align_key_object(125.0, 25.0));
        assert_eq!(st.align_key(), Some(vec![0, 1]));
        crate::document::controller::Controller::hide_selection(&mut st.tabs[0].model);
        assert!(st.tabs[0].model.document().selection.is_empty());
        assert_eq!(st.align_key(), None);
    }

    #[test]
    fn a_selection_that_keeps_the_key_keeps_it() {
        let mut st = state_with_three_rects(
            vec![
                make_rect(0.0, 0.0, 50.0, 50.0),
                make_rect(100.0, 0.0, 50.0, 50.0),
            ],
            vec![vec![0, 0], vec![0, 1]],
        );
        st.align_panel.align_to = AlignTo::KeyObject;
        assert!(st.try_designate_align_key_object(125.0, 25.0));
        assert_eq!(st.align_key(), Some(vec![0, 1]));
        crate::document::controller::Controller::select_all(&mut st.tabs[0].model);
        assert_eq!(st.align_key(), Some(vec![0, 1]));
    }

    #[test]
    fn a_key_designated_in_the_second_tab_is_that_tabs_alone() {
        let mut st = state_with_three_rects(
            vec![
                make_rect(0.0, 0.0, 50.0, 50.0),
                make_rect(100.0, 0.0, 50.0, 50.0),
            ],
            vec![vec![0, 0], vec![0, 1]],
        );
        tab_with_rects(
            &mut st,
            vec![
                make_rect(0.0, 0.0, 50.0, 50.0),
                make_rect(300.0, 0.0, 50.0, 50.0),
            ],
            vec![vec![0, 0], vec![0, 1]],
        );
        st.active_tab = 1;
        st.align_panel.align_to = AlignTo::KeyObject;
        assert!(st.try_designate_align_key_object(325.0, 25.0));
        assert_eq!(st.align_key(), Some(vec![0, 1]));
        st.active_tab = 0;
        assert_eq!(st.align_key(), None);
    }

    #[test]
    fn the_panel_scopes_read_the_shown_tabs_key() {
        let mut st = key_in_a_then_b_shown();
        let panel_b = crate::workspace::dock_panel::build_live_panel_overrides(&st);
        let state_b = crate::workspace::dock_panel::build_live_state_map(&st);
        assert_eq!(panel_b.get("key_object_path"), Some(&serde_json::Value::Null));
        assert_eq!(state_b.get("align_key_object_path"), Some(&serde_json::Value::Null));
        st.active_tab = 0;
        let expected = serde_json::json!({"__path__": [0, 1]});
        let panel_a = crate::workspace::dock_panel::build_live_panel_overrides(&st);
        let state_a = crate::workspace::dock_panel::build_live_state_map(&st);
        assert_eq!(panel_a.get("key_object_path"), Some(&expected));
        assert_eq!(state_a.get("align_key_object_path"), Some(&expected));
    }
}

#[cfg(test)]
mod ensure_paragraph_wrapper_tests {
    use super::*;
    use crate::geometry::tspan::Tspan;

    fn body(content: &str) -> Tspan {
        Tspan { content: content.into(), ..Tspan::default_tspan() }
    }

    fn wrapper_with_content(content: &str) -> Tspan {
        Tspan {
            content: content.into(),
            jas_role: Some("paragraph".into()),
            ..Tspan::default_tspan()
        }
    }

    #[test]
    fn no_wrapper_inserts_empty_wrapper_at_index_0() {
        // Fresh text: just a body tspan with content, no wrapper.
        // ensure_paragraph_wrapper must prepend an empty wrapper so
        // build_segments_from_text counts the body's chars toward the
        // segment range. Without this, area-text wrapping disappears
        // the moment a paragraph-panel control is clicked.
        let mut tspans = vec![body("Hello world")];
        let idx = ensure_paragraph_wrapper(&mut tspans);
        assert_eq!(idx, vec![0]);
        assert_eq!(tspans.len(), 2);
        assert_eq!(tspans[0].jas_role.as_deref(), Some("paragraph"));
        assert!(tspans[0].content.is_empty());
        assert_eq!(tspans[1].content, "Hello world");
        assert!(tspans[1].jas_role.is_none());
    }

    #[test]
    fn wrapper_with_content_is_repaired_to_empty_wrapper_plus_body() {
        // Legacy "promote first tspan" corruption: a wrapper that
        // also carries body content. ensure_paragraph_wrapper must
        // demote it to a body tspan and prepend a fresh empty
        // wrapper that inherits the paragraph attrs.
        let mut bad = wrapper_with_content("Hello world");
        bad.text_align = Some("center".into());
        bad.jas_left_indent = Some(12.0);
        let mut tspans = vec![bad];
        let idx = ensure_paragraph_wrapper(&mut tspans);
        assert_eq!(idx, vec![0]);
        assert_eq!(tspans.len(), 2);
        // New wrapper at 0 — empty content, paragraph attrs lifted.
        assert_eq!(tspans[0].jas_role.as_deref(), Some("paragraph"));
        assert!(tspans[0].content.is_empty());
        assert_eq!(tspans[0].text_align.as_deref(), Some("center"));
        assert_eq!(tspans[0].jas_left_indent, Some(12.0));
        // Demoted body at 1 — keeps content, paragraph attrs cleared.
        assert!(tspans[1].jas_role.is_none());
        assert_eq!(tspans[1].content, "Hello world");
        assert!(tspans[1].text_align.is_none());
        assert!(tspans[1].jas_left_indent.is_none());
    }

    #[test]
    fn empty_wrapper_already_present_returns_existing_index() {
        // Already in canonical form: empty wrapper followed by body.
        // ensure_paragraph_wrapper must not insert a duplicate.
        let mut tspans = vec![
            Tspan {
                jas_role: Some("paragraph".into()),
                ..Tspan::default_tspan()
            },
            body("Hello world"),
        ];
        let idx = ensure_paragraph_wrapper(&mut tspans);
        assert_eq!(idx, vec![0]);
        assert_eq!(tspans.len(), 2);
    }

    #[test]
    fn align_left_click_preserves_full_segment_coverage() {
        // End-to-end: a fresh area-text element (just-typed content,
        // no wrapper). User clicks align-left in the Paragraph panel
        // → apply_paragraph_panel_to_selection runs → the resulting
        // tspans must yield one segment that covers every char of
        // the rendered content. Otherwise the layout's effective
        // slice is shorter than the content, the gap-fill default
        // segment lays the rest out *under* the same lines, and the
        // user sees the text collapse to a single visible line.
        use crate::algorithms::text_layout_paragraph::build_segments_from_text;
        use crate::geometry::element::{Color, CommonProps, Element, Fill, LayerElem, TextElem};
        use crate::document::document::{Document, ElementSelection};

        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        let text = TextElem::from_string(
            0.0, 0.0,
            "Hello world this is a longer paragraph",
            "sans-serif", 16.0,
            "normal", "normal", "none",
            300.0, 200.0,
            Some(Fill::new(Color::BLACK)),
            None,
            CommonProps::default(),
        );
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Text(text))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps {
                name: Some("L".into()),
                ..Default::default()
            },
            color: None,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        };
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        // Default panel state has align_left = true — matches the
        // post-click steady state. The apply must still produce a
        // segment covering every char regardless.
        st.apply_paragraph_panel_to_selection();

        let new_elem = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap();
        let new_t = match new_elem {
            Element::Text(t) => t,
            _ => panic!("expected Text"),
        };
        assert_eq!(new_t.tspans.len(), 2, "expected wrapper + body");
        assert_eq!(new_t.tspans[0].jas_role.as_deref(), Some("paragraph"));
        assert!(new_t.tspans[0].content.is_empty());
        assert_eq!(new_t.tspans[1].content, "Hello world this is a longer paragraph");

        let content = new_t.content();
        let segs = build_segments_from_text(&new_t.tspans, &content, true);
        assert_eq!(segs.len(), 1, "expected one paragraph segment");
        assert_eq!(segs[0].char_start, 0);
        assert_eq!(segs[0].char_end, content.chars().count(),
                   "segment must cover every char so the layout sees the full content");
    }

    #[test]
    fn justify_left_click_writes_justify_to_wrapper() {
        // Fresh area text → user clicks justify_left in the Paragraph
        // panel → wrapper must carry text-align="justify" and
        // text-align-last="left", which the renderer's justify_layout
        // turns into actual word-spacing stretch. Without this the
        // user sees no visible change ("the justify buttons do
        // nothing").
        use crate::algorithms::text_layout::TextAlign;
        use crate::algorithms::text_layout_paragraph::build_segments_from_text;
        use crate::geometry::element::{Color, CommonProps, Element, Fill, LayerElem, TextElem};
        use crate::document::document::{Document, ElementSelection};

        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        let text = TextElem::from_string(
            0.0, 0.0,
            "Hello world this is a longer paragraph",
            "sans-serif", 16.0,
            "normal", "normal", "none",
            300.0, 200.0,
            Some(Fill::new(Color::BLACK)),
            None,
            CommonProps::default(),
        );
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Text(text))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps {
                name: Some("L".into()),
                ..Default::default()
            },
            color: None,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        };
        st.tabs[st.active_tab].model.set_document_for_test(doc);

        // Mimic the dispatch sequence the toggle handler runs for a
        // click on justify_left:
        //   sync → set field → apply
        st.sync_paragraph_panel_from_selection();
        st.paragraph_panel.align_left = false;
        st.paragraph_panel.align_center = false;
        st.paragraph_panel.align_right = false;
        st.paragraph_panel.justify_left = true;
        st.paragraph_panel.justify_center = false;
        st.paragraph_panel.justify_right = false;
        st.paragraph_panel.justify_all = false;
        st.apply_paragraph_panel_to_selection();

        let new_elem = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap();
        let new_t = match new_elem {
            Element::Text(t) => t,
            _ => panic!("expected Text"),
        };
        // Wrapper must carry the justify pair.
        let wrapper = new_t.tspans.iter()
            .find(|t| t.jas_role.as_deref() == Some("paragraph"))
            .expect("wrapper must exist after apply");
        assert_eq!(wrapper.text_align.as_deref(), Some("justify"),
                   "wrapper must store text-align=justify");
        assert_eq!(wrapper.text_align_last.as_deref(), Some("left"),
                   "wrapper must store text-align-last=left for justify_left");
        // Segment must surface this as TextAlign::Justify so layout
        // routes through justify_layout (else justify is invisible).
        let content = new_t.content();
        let segs = build_segments_from_text(&new_t.tspans, &content, true);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].text_align, TextAlign::Justify,
                   "segment must be TextAlign::Justify so layout justifies");
    }
}

// OP_LOG.md Increment 1: regression guards for self-bracketing panel/menu
// mutators that are invoked directly (not via the `snapshot` YAML effect).
// Each must open + commit exactly one undo transaction so the committing
// write never trips the `set_document outside a transaction` assert and the
// whole operation is a single undo step.
#[cfg(test)]
mod oplog_bracket_tests {
    use super::*;
    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{
        Color, CommonProps, Element, Fill, LayerElem, RectElem, TextElem,
    };

    fn state_with_layer(children: Vec<Element>, selection: Vec<Vec<usize>>) -> AppState {
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(super::TabState::new());
            st.active_tab = 0;
        }
        let layer = Element::Layer(LayerElem {
            children: children.into_iter().map(std::rc::Rc::new).collect(),
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".into()), ..Default::default() },
            color: None,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: selection.into_iter().map(ElementSelection::all).collect(),
            ..Document::default()
        };
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        st
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Element {
        Element::Rect(RectElem {
            x, y, width: w, height: h, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        })
    }

    #[test]
    fn character_panel_whole_element_write_is_one_undo_step() {
        // Applying the Character panel to a whole selected text element (no
        // active edit session) routes through the whole-element loop, which
        // the panel handler does NOT bracket. It must self-bracket: one
        // committing write, one undo step, no out-of-transaction panic.
        let text = TextElem::from_string(
            0.0, 0.0, "Hello", "sans-serif", 16.0,
            "normal", "normal", "none", 300.0, 200.0,
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        );
        let mut st = state_with_layer(vec![Element::Text(text)], vec![vec![0, 0]]);
        assert!(!st.tabs[st.active_tab].model.can_undo());

        st.character_panel.font_size = 48.0;
        st.apply_character_panel_to_selection("font_size");

        // Change landed.
        match st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap() {
            Element::Text(t) => assert_eq!(t.font_size, 48.0),
            other => panic!("expected Text, got {other:?}"),
        }
        // Exactly one undo step restores the original font size.
        let m = &mut st.tabs[st.active_tab].model;
        assert!(m.can_undo(), "the whole-element write pushed a checkpoint");
        m.undo();
        assert!(!m.can_undo(), "it was a single undo step");
        match m.document().get_element(&vec![0, 0]).unwrap() {
            Element::Text(t) => assert_eq!(t.font_size, 16.0, "undo restored the font size"),
            other => panic!("expected Text, got {other:?}"),
        }
    }

    /// THE PARITY HALF of the Swift repair in
    /// `JasSwift/Tests/Document/CopySiteOmissionTests.swift`
    /// (`characterApplyKeepsTextIdentityAndPaint`).
    ///
    /// Swift's `Controller.applyTextAttrs` rebuilt `Text` field by field and
    /// so destroyed the element's name, id, blend mode and mask on every
    /// Character-panel apply — an `id` loss, i.e. a direct violation of the
    /// ratified Preservation Law. THIS port never had the defect, because the
    /// loop below is `let mut new_t = t.clone(); set_character_attrs!(...)`.
    /// Untested, though, "Rust already conforms" was only an inspection. This
    /// pins it, so the clone can never quietly become a rebuild here either.
    ///
    /// Asserted BY FIELD rather than by comparing whole structs: a whole-struct
    /// comparison is exactly the check that is blind to this class, because
    /// both sides would be built the same wrong way.
    #[test]
    fn character_panel_apply_preserves_identity_and_paint() {
        use crate::geometry::element::{BlendMode, Mask, PathCommand, TextPathElem};
        let common = CommonProps {
            name: Some("Section title".into()),
            id: Some("txt-1".into()),
            mode: BlendMode::Multiply,
            mask: Some(Box::new(Mask {
                subtree: Box::new(rect(1.0, 2.0, 3.0, 4.0)),
                clip: false, invert: false, disabled: false,
                linked: true, unlink_transform: None,
            })),
            ..Default::default()
        };
        let text = TextElem::from_string(
            0.0, 0.0, "Headline", "serif", 12.0,
            "normal", "normal", "none", 0.0, 0.0,
            Some(Fill::new(Color::BLACK)), None, common.clone(),
        );
        let text_path = TextPathElem::from_string(
            vec![PathCommand::MoveTo { x: 0.0, y: 0.0 },
                 PathCommand::LineTo { x: 100.0, y: 0.0 }],
            "On a path", 0.0, "serif", 12.0,
            "normal", "normal", "none",
            Some(Fill::new(Color::BLACK)), None,
            CommonProps { name: Some("Curved label".into()),
                          id: Some("tp-1".into()),
                          mode: BlendMode::Screen,
                          ..common.clone() },
        );
        let mut st = state_with_layer(
            vec![Element::Text(text), Element::TextPath(text_path)],
            vec![vec![0, 0], vec![0, 1]],
        );

        st.character_panel.font_size = 24.0;
        st.apply_character_panel_to_selection("font_size");

        let doc = st.tab().unwrap().model.document().clone();
        match doc.get_element(&vec![0, 0]).unwrap() {
            Element::Text(t) => {
                // The edit landed, so nothing below is vacuous.
                assert_eq!(t.font_size, 24.0);
                assert_eq!(t.common.name.as_deref(), Some("Section title"));
                assert_eq!(t.common.id.as_deref(), Some("txt-1"));
                assert_eq!(t.common.mode, BlendMode::Multiply);
                assert!(t.common.mask.is_some(), "the mask survived the apply");
            }
            other => panic!("expected Text, got {other:?}"),
        }
        match doc.get_element(&vec![0, 1]).unwrap() {
            Element::TextPath(tp) => {
                assert_eq!(tp.font_size, 24.0);
                assert_eq!(tp.common.name.as_deref(), Some("Curved label"));
                assert_eq!(tp.common.id.as_deref(), Some("tp-1"));
                assert_eq!(tp.common.mode, BlendMode::Screen);
                assert!(tp.common.mask.is_some(), "the mask survived the apply");
            }
            other => panic!("expected TextPath, got {other:?}"),
        }
    }

    #[test]
    fn boolean_union_with_auto_simplify_is_one_undo_step() {
        // The boolean op and its post-op auto-simplify both join the
        // apply_boolean_operation with_txn (OP_LOG.md §5/§9): one undo step and
        // one journaled Transaction. (Previously this rode the deleted
        // take_snapshot parameter.)
        let mut st = state_with_layer(
            vec![rect(0.0, 0.0, 20.0, 20.0), rect(10.0, 10.0, 20.0, 20.0)],
            vec![vec![0, 0], vec![0, 1]],
        );
        st.boolean_panel.apply_simplify_after_op = true;
        st.boolean_panel.simplify_precision = 0.1;
        assert!(!st.tabs[st.active_tab].model.can_undo());

        st.apply_boolean_operation("union");

        // Union collapsed the two siblings into a single output child.
        let n_after = st.tab().unwrap().model.document().layers[0]
            .children().map(|c| c.len()).unwrap_or(0);
        assert_eq!(n_after, 1, "union leaves one output path");

        // Boolean + simplify is exactly one journaled transaction (OP_LOG.md §9).
        assert_eq!(
            st.tab().unwrap().model.journal().len(), 1,
            "boolean + auto-simplify is one transaction",
        );

        // Exactly one undo step restores the two original rects.
        let m = &mut st.tabs[st.active_tab].model;
        assert!(m.can_undo(), "boolean+simplify pushed a checkpoint");
        m.undo();
        assert!(!m.can_undo(), "boolean+simplify is a single undo step");
        assert_eq!(m.journal_head(), 0, "undo moved the journal cursor back");
        let n_restored = m.document().layers[0]
            .children().map(|c| c.len()).unwrap_or(0);
        assert_eq!(n_restored, 2, "undo restored both rects");
    }
}

// ── Character panel apply-to-selection seam tests ────────────────
//
// Cross-language-equivalent port of the Python reference suite
// jas/panels/character_panel_state_test.py. Python exposes a pure
// `_attrs_from_panel` helper; the Rust apply is inline in
// `apply_character_panel_to_selection`, so these tests drive the
// full panel -> whole-element write path (no active edit session ->
// object-level write) and assert the resulting Text attribute
// matches the SAME input->output values as Python. Also covers the
// pure helpers (fmt_num / parse_style_name / text_decoration_from_flags)
// and the Auto-leading hooks (character_element_has_auto_leading /
// character_panel_post_write).
#[cfg(test)]
mod character_panel_apply_tests {
    use super::*;
    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{
        Color, CommonProps, Element, Fill, LayerElem, RectElem, TextElem, TextPathElem,
    };

    fn text12() -> TextElem {
        TextElem::from_string(
            0.0, 0.0, "hello", "sans-serif", 12.0,
            "normal", "normal", "none", 0.0, 0.0,
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        )
    }

    fn state_with_element(elem: Element, selected: bool) -> AppState {
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(elem)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".into()), ..Default::default() },
            color: None,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: if selected {
                vec![ElementSelection::all(vec![0, 0])]
            } else {
                vec![]
            },
            ..Document::default()
        };
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        st
    }

    fn get_text(st: &AppState) -> TextElem {
        match st.tab().unwrap().model.document().get_element(&vec![0usize, 0]).unwrap() {
            Element::Text(t) => t.clone(),
            other => panic!("expected Text, got {other:?}"),
        }
    }

    /// CHARPANEL: a deliberately RICH text element — every character
    /// attribute differs from the Character panel's default, so a
    /// whole-rebuild apply shows up as a diff on every one of them.
    /// Mirrors the corpus's shared `rich_run`
    /// (`test_fixtures/character_apply/panel_edit.json`).
    fn rich_text() -> TextElem {
        let mut t = TextElem::from_string(
            0.0, 0.0, "hello", "Georgia", 30.0,
            "bold", "italic", "underline", 0.0, 0.0,
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        );
        t.text_transform = "uppercase".into();
        t.font_variant = String::new();
        t.baseline_shift = "4pt".into();
        t.line_height = "40pt".into();
        t.letter_spacing = "0.08em".into();
        t.xml_lang = "fr".into();
        t.aa_mode = "Crisp".into();
        t.rotate = "15".into();
        t.horizontal_scale = "120".into();
        t.vertical_scale = "90".into();
        t.kerning = "Optical".into();
        t
    }

    /// CHARPANEL red repro: the rich element is selected, the panel sits
    /// at its defaults (which is where it sits for every control the
    /// display does not mirror), the user commits ONE field — Tracking.
    /// Only `letter_spacing` may change; every other character attribute
    /// must come back bit-for-bit.
    #[test]
    fn tracking_edit_preserves_every_other_character_attr() {
        let rich = rich_text();
        let mut st = state_with_element(Element::Text(rich.clone()), true);
        st.character_panel.tracking = 50.0;
        st.apply_character_panel_to_selection("tracking");
        let t = get_text(&st);
        assert_eq!(t.letter_spacing, "0.05em", "the edited field lands");
        assert_eq!(t.font_family, rich.font_family, "font_family preserved");
        assert_eq!(t.font_size, rich.font_size, "font_size preserved");
        assert_eq!(t.font_weight, rich.font_weight, "font_weight preserved");
        assert_eq!(t.font_style, rich.font_style, "font_style preserved");
        assert_eq!(t.text_decoration, rich.text_decoration, "text_decoration preserved");
        assert_eq!(t.text_transform, rich.text_transform, "text_transform preserved");
        assert_eq!(t.font_variant, rich.font_variant, "font_variant preserved");
        assert_eq!(t.baseline_shift, rich.baseline_shift, "baseline_shift preserved");
        assert_eq!(t.line_height, rich.line_height, "line_height preserved");
        assert_eq!(t.xml_lang, rich.xml_lang, "xml_lang preserved");
        assert_eq!(t.aa_mode, rich.aa_mode, "aa_mode preserved");
        assert_eq!(t.rotate, rich.rotate, "rotate preserved");
        assert_eq!(t.horizontal_scale, rich.horizontal_scale, "horizontal_scale preserved");
        assert_eq!(t.vertical_scale, rich.vertical_scale, "vertical_scale preserved");
        assert_eq!(t.kerning, rich.kerning, "kerning preserved");
    }

    /// Build a default-panel state over a 12pt Text, run the provided
    /// mutation on the Character panel, commit `edited`, and return the
    /// element. The apply is FIELD-SCOPED, so every case must name the
    /// field the user committed.
    fn apply_and_get(
        edited: &str, modify: impl FnOnce(&mut CharacterPanelState),
    ) -> TextElem {
        let mut st = state_with_element(Element::Text(text12()), true);
        modify(&mut st.character_panel);
        st.apply_character_panel_to_selection(edited);
        get_text(&st)
    }

    // ── font_size ────────────────────────────────────────────────
    #[test]
    fn font_size_24_on_12pt_text() {
        let t = apply_and_get("font_size", |cp| cp.font_size = 24.0);
        assert_eq!(t.font_size, 24.0);
    }

    // ── style_name -> font_weight / font_style ───────────────────
    #[test]
    fn style_bold() {
        let t = apply_and_get("style_name", |cp| cp.style_name = "Bold".into());
        assert_eq!(t.font_weight, "bold");
        assert_eq!(t.font_style, "normal");
    }

    #[test]
    fn style_italic() {
        let t = apply_and_get("style_name", |cp| cp.style_name = "Italic".into());
        assert_eq!(t.font_weight, "normal");
        assert_eq!(t.font_style, "italic");
    }

    #[test]
    fn style_bold_italic() {
        let t = apply_and_get("style_name", |cp| cp.style_name = "Bold Italic".into());
        assert_eq!(t.font_weight, "bold");
        assert_eq!(t.font_style, "italic");
    }

    #[test]
    fn style_regular() {
        // Start from a bold element, click Regular -> back to normal.
        let mut base = text12();
        base.font_weight = "bold".into();
        base.font_style = "italic".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.style_name = "Regular".into();
        st.apply_character_panel_to_selection("style_name");
        let t = get_text(&st);
        assert_eq!(t.font_weight, "normal");
        assert_eq!(t.font_style, "normal");
    }

    // ── caps / small-caps ────────────────────────────────────────
    #[test]
    fn all_caps() {
        let t = apply_and_get("all_caps", |cp| cp.all_caps = true);
        assert_eq!(t.text_transform, "uppercase");
        assert_eq!(t.font_variant, "");
    }

    #[test]
    fn small_caps() {
        let t = apply_and_get("small_caps", |cp| cp.small_caps = true);
        assert_eq!(t.font_variant, "small-caps");
        assert_eq!(t.text_transform, "");
    }

    #[test]
    fn all_caps_wins_over_small_caps() {
        let t = apply_and_get("all_caps", |cp| { cp.all_caps = true; cp.small_caps = true; });
        assert_eq!(t.text_transform, "uppercase");
        assert_eq!(t.font_variant, "");
    }

    // ── text-decoration ──────────────────────────────────────────
    #[test]
    fn underline_only() {
        let t = apply_and_get("underline", |cp| cp.underline = true);
        assert_eq!(t.text_decoration, "underline");
    }

    #[test]
    fn strikethrough_only() {
        let t = apply_and_get("strikethrough", |cp| cp.strikethrough = true);
        assert_eq!(t.text_decoration, "line-through");
    }

    #[test]
    fn underline_and_strikethrough_alphabetical() {
        // The list is alphabetical whichever toggle got there first — and the
        // token the user did NOT commit comes from the ELEMENT, so the panel
        // is left at its false strikethrough default on purpose.
        let mut base = text12();
        base.text_decoration = "line-through".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.underline = true;
        assert!(!st.character_panel.strikethrough, "the panel is NOT mirrored");
        st.apply_character_panel_to_selection("underline");
        assert_eq!(get_text(&st).text_decoration, "line-through underline");
    }

    /// CHARPANEL repair: the reported data loss. The element is struck
    /// through, the user clicks Underline, and the panel's strikethrough flag
    /// is at its `false` default — because nothing in the law obliges the
    /// panel to have mirrored the selection. The strikethrough must survive.
    #[test]
    fn underlining_a_struck_element_keeps_the_line_through() {
        let mut base = text12();
        base.text_decoration = "line-through".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.underline = true;
        st.apply_character_panel_to_selection("underline");
        assert_eq!(get_text(&st).text_decoration, "line-through underline");
    }

    #[test]
    fn un_underlining_keeps_the_line_through() {
        let mut base = text12();
        base.text_decoration = "line-through underline".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.underline = false;
        st.apply_character_panel_to_selection("underline");
        assert_eq!(get_text(&st).text_decoration, "line-through");
    }

    #[test]
    fn striking_an_underlined_element_keeps_the_underline() {
        let mut base = text12();
        base.text_decoration = "underline".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.strikethrough = true;
        st.apply_character_panel_to_selection("strikethrough");
        assert_eq!(get_text(&st).text_decoration, "line-through underline");
    }

    /// The CASE half of the sibling rule: turning one toggle off must not
    /// clear the other's attribute, because the sibling is read from the
    /// element rather than from the panel's stale default.
    #[test]
    fn all_caps_off_keeps_a_small_caps_variant() {
        let mut base = text12();
        base.font_variant = "small-caps".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.all_caps = false;
        st.apply_character_panel_to_selection("all_caps");
        let t = get_text(&st);
        assert_eq!(t.font_variant, "small-caps");
        assert_eq!(t.text_transform, "");
    }

    #[test]
    fn small_caps_off_keeps_the_all_caps() {
        let mut base = text12();
        base.text_transform = "uppercase".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.small_caps = false;
        st.apply_character_panel_to_selection("small_caps");
        assert_eq!(get_text(&st).text_transform, "uppercase");
    }

    /// And the ruling on a conflict: the COMMITTED toggle wins. This is the
    /// case the two ports disagreed on before the repair — Swift's view
    /// mirror made the element's All Caps win and the click no-oped.
    #[test]
    fn small_caps_on_replaces_the_all_caps() {
        let mut base = text12();
        base.text_transform = "uppercase".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.small_caps = true;
        st.apply_character_panel_to_selection("small_caps");
        let t = get_text(&st);
        assert_eq!(t.text_transform, "");
        assert_eq!(t.font_variant, "small-caps");
    }

    /// The BASELINE_SHIFT third: three fields, one attribute.
    #[test]
    fn superscript_off_keeps_the_elements_numeric_shift() {
        let mut base = text12();
        base.baseline_shift = "4pt".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.superscript = false;
        st.apply_character_panel_to_selection("superscript");
        assert_eq!(get_text(&st).baseline_shift, "4pt");
    }

    #[test]
    fn superscript_off_keeps_the_elements_subscript() {
        let mut base = text12();
        base.baseline_shift = "sub".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.superscript = false;
        st.apply_character_panel_to_selection("superscript");
        assert_eq!(get_text(&st).baseline_shift, "sub");
    }

    #[test]
    fn a_zero_number_defers_to_the_elements_superscript() {
        // 0 is exactly what the numeric input DISPLAYS while super is set, so
        // committing it carries no intent.
        let mut base = text12();
        base.baseline_shift = "super".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.baseline_shift = 0.0;
        st.apply_character_panel_to_selection("baseline_shift");
        assert_eq!(get_text(&st).baseline_shift, "super");
    }

    #[test]
    fn an_explicit_number_replaces_the_superscript() {
        let mut base = text12();
        base.baseline_shift = "super".into();
        let mut st = state_with_element(Element::Text(base), true);
        st.character_panel.baseline_shift = 6.0;
        st.apply_character_panel_to_selection("baseline_shift");
        assert_eq!(get_text(&st).baseline_shift, "6pt");
    }

    // ── leading -> line-height ───────────────────────────────────
    #[test]
    fn leading_auto_empties_line_height() {
        // Default leading 14.4 == 12 * 1.2 (Auto) -> empty.
        let t = apply_and_get("leading", |_cp| {});
        assert_eq!(t.line_height, "");
    }

    #[test]
    fn leading_explicit_writes_pt() {
        let t = apply_and_get("leading", |cp| cp.leading = 20.0);
        assert_eq!(t.line_height, "20pt");
    }

    // ── tracking -> letter-spacing ───────────────────────────────
    #[test]
    fn tracking_zero_empties() {
        let t = apply_and_get("tracking", |_cp| {});
        assert_eq!(t.letter_spacing, "");
    }

    #[test]
    fn tracking_25_is_0025em() {
        let t = apply_and_get("tracking", |cp| cp.tracking = 25.0);
        assert_eq!(t.letter_spacing, "0.025em");
    }

    // ── kerning ──────────────────────────────────────────────────
    #[test]
    fn kerning_default_empties() {
        // The untouched default is "Auto" (the workspace's declared value,
        // gated by `character_panel_defaults_match_the_workspace`), which
        // `kerning_attr` maps to the empty attribute.
        let t = apply_and_get("kerning", |_cp| {});
        assert_eq!(t.kerning, "");
    }

    #[test]
    fn kerning_empty_string_empties() {
        // The pre-gate default. Kept as a case because "" is still reachable
        // from a cleared combo entry, and it must mean what "Auto" means.
        let t = apply_and_get("kerning", |cp| cp.kerning = String::new());
        assert_eq!(t.kerning, "");
    }

    #[test]
    fn kerning_auto_empties() {
        let t = apply_and_get("kerning", |cp| cp.kerning = "Auto".into());
        assert_eq!(t.kerning, "");
    }

    #[test]
    fn kerning_zero_string_empties() {
        let t = apply_and_get("kerning", |cp| cp.kerning = "0".into());
        assert_eq!(t.kerning, "");
    }

    #[test]
    fn kerning_50_is_005em() {
        let t = apply_and_get("kerning", |cp| cp.kerning = "50".into());
        assert_eq!(t.kerning, "0.05em");
    }

    #[test]
    fn kerning_optical_passes_through() {
        let t = apply_and_get("kerning", |cp| cp.kerning = "Optical".into());
        assert_eq!(t.kerning, "Optical");
    }

    #[test]
    fn kerning_metrics_passes_through() {
        let t = apply_and_get("kerning", |cp| cp.kerning = "Metrics".into());
        assert_eq!(t.kerning, "Metrics");
    }

    // ── baseline-shift ───────────────────────────────────────────
    #[test]
    fn baseline_shift_zero_empties() {
        let t = apply_and_get("baseline_shift", |_cp| {});
        assert_eq!(t.baseline_shift, "");
    }

    #[test]
    fn baseline_shift_numeric_pt() {
        let t = apply_and_get("baseline_shift", |cp| cp.baseline_shift = 3.0);
        assert_eq!(t.baseline_shift, "3pt");
    }

    #[test]
    fn baseline_shift_super_wins() {
        let t = apply_and_get("superscript", |cp| { cp.superscript = true; cp.baseline_shift = 5.0; });
        assert_eq!(t.baseline_shift, "super");
    }

    #[test]
    fn baseline_shift_sub() {
        let t = apply_and_get("subscript", |cp| cp.subscript = true);
        assert_eq!(t.baseline_shift, "sub");
    }

    // ── character rotation ───────────────────────────────────────
    #[test]
    fn rotation_zero_empties() {
        let t = apply_and_get("character_rotation", |_cp| {});
        assert_eq!(t.rotate, "");
    }

    #[test]
    fn rotation_15() {
        let t = apply_and_get("character_rotation", |cp| cp.character_rotation = 15.0);
        assert_eq!(t.rotate, "15");
    }

    // ── h/v scale ────────────────────────────────────────────────
    #[test]
    fn scale_identity_empties() {
        // Each scale is its own group, so the identity has to be committed
        // through its own field — one apply cannot clear both.
        let t = apply_and_get("horizontal_scale", |_cp| {});
        assert_eq!(t.horizontal_scale, "");
        let t = apply_and_get("vertical_scale", |_cp| {});
        assert_eq!(t.vertical_scale, "");
    }

    #[test]
    fn horizontal_scale_120() {
        let t = apply_and_get("horizontal_scale", |cp| cp.horizontal_scale = 120.0);
        assert_eq!(t.horizontal_scale, "120");
    }

    #[test]
    fn vertical_scale_120() {
        let t = apply_and_get("vertical_scale", |cp| cp.vertical_scale = 120.0);
        assert_eq!(t.vertical_scale, "120");
    }

    // ── language / anti-aliasing ─────────────────────────────────
    #[test]
    fn language_fr() {
        let t = apply_and_get("language", |cp| cp.language = "fr".into());
        assert_eq!(t.xml_lang, "fr");
    }

    #[test]
    fn anti_aliasing_sharp_empties() {
        let t = apply_and_get("anti_aliasing", |cp| cp.anti_aliasing = "Sharp".into());
        assert_eq!(t.aa_mode, "");
    }

    #[test]
    fn anti_aliasing_crisp_passes_through() {
        let t = apply_and_get("anti_aliasing", |cp| cp.anti_aliasing = "Crisp".into());
        assert_eq!(t.aa_mode, "Crisp");
    }

    // ── end-to-end: font_family write + no-op on empty selection ─
    #[test]
    fn font_family_written_to_selected_text() {
        let t = apply_and_get("font_family", |cp| cp.font_family = "Arial".into());
        assert_eq!(t.font_family, "Arial");
    }

    #[test]
    fn no_op_when_selection_empty() {
        // Mirrors Python TestApplyEndToEnd.test_no_op_when_selection_empty:
        // apply with an empty selection touches nothing and pushes no
        // undo step.
        let mut st = state_with_element(Element::Text(text12()), false);
        st.character_panel.font_family = "Arial".into();
        st.apply_character_panel_to_selection("font_family");
        let t = get_text(&st);
        assert_eq!(t.font_family, "sans-serif", "empty selection must not write");
        assert!(!st.tabs[st.active_tab].model.can_undo(),
                "no-op apply pushes no undo step");
    }

    // ── end-to-end applies to TextPath too ───────────────────────
    #[test]
    fn underline_written_to_selected_textpath() {
        let tp = TextPathElem::from_string(
            vec![], "hi", 0.0, "serif", 12.0,
            "normal", "normal", "none",
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        );
        let mut st = state_with_element(Element::TextPath(tp), true);
        st.character_panel.underline = true;
        st.apply_character_panel_to_selection("underline");
        match st.tab().unwrap().model.document().get_element(&vec![0usize, 0]).unwrap() {
            Element::TextPath(t) => assert_eq!(t.text_decoration, "underline"),
            other => panic!("expected TextPath, got {other:?}"),
        }
    }

    // ── pure helpers (mirror Python TestFmtNum / TestStyleName /
    //    TestTextDecoration) ──────────────────────────────────────
    #[test]
    fn fmt_num_matches_python() {
        assert_eq!(fmt_num(12.0), "12");
        assert_eq!(fmt_num(14.4), "14.4");
        assert_eq!(fmt_num(14.5000), "14.5");
        assert_eq!(fmt_num(-3.0), "-3");
    }

    #[test]
    fn parse_style_name_matches_python() {
        assert_eq!(parse_style_name("Regular"), Some(("normal".into(), "normal".into())));
        assert_eq!(parse_style_name("Italic"), Some(("normal".into(), "italic".into())));
        assert_eq!(parse_style_name("Bold"), Some(("bold".into(), "normal".into())));
        assert_eq!(parse_style_name("Bold Italic"), Some(("bold".into(), "italic".into())));
        // Unknown names leave weight/style untouched (None).
        assert_eq!(parse_style_name("Something Weird"), None);
    }

    #[test]
    fn text_decoration_from_flags_matches_python() {
        assert_eq!(text_decoration_from_flags(false, false), "");
        assert_eq!(text_decoration_from_flags(true, false), "underline");
        assert_eq!(text_decoration_from_flags(false, true), "line-through");
        assert_eq!(text_decoration_from_flags(true, true), "line-through underline");
    }

    // ── Auto-leading hooks ───────────────────────────────────────
    #[test]
    fn has_auto_leading_true_for_empty_line_height() {
        let st = state_with_element(Element::Text(text12()), true);
        assert!(st.character_element_has_auto_leading());
    }

    #[test]
    fn has_auto_leading_false_for_explicit_line_height() {
        let mut t = text12();
        t.line_height = "20pt".into();
        let st = state_with_element(Element::Text(t), true);
        assert!(!st.character_element_has_auto_leading());
    }

    #[test]
    fn has_auto_leading_true_for_textpath_empty_line_height() {
        let tp = TextPathElem::from_string(
            vec![], "hi", 0.0, "serif", 12.0,
            "normal", "normal", "none",
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        );
        let st = state_with_element(Element::TextPath(tp), true);
        assert!(st.character_element_has_auto_leading());
    }

    #[test]
    fn has_auto_leading_false_for_empty_selection() {
        let st = state_with_element(Element::Text(text12()), false);
        assert!(!st.character_element_has_auto_leading());
    }

    #[test]
    fn has_auto_leading_false_for_non_text_selection() {
        let r = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let st = state_with_element(r, true);
        assert!(!st.character_element_has_auto_leading());
    }

    #[test]
    fn post_write_font_size_bumps_leading_when_auto() {
        let mut st = state_with_element(Element::Text(text12()), true); // line_height "" = Auto
        st.character_panel.font_size = 24.0;
        st.character_panel.leading = 14.4;
        st.character_panel_post_write("font_size");
        assert_eq!(st.character_panel.leading, 24.0 * 1.2);
    }

    #[test]
    fn post_write_does_nothing_for_other_keys() {
        let mut st = state_with_element(Element::Text(text12()), true);
        st.character_panel.font_size = 24.0;
        st.character_panel.leading = 14.4;
        st.character_panel_post_write("tracking");
        assert_eq!(st.character_panel.leading, 14.4);
    }

    #[test]
    fn font_size_commit_then_deselect_shows_the_bumped_auto_leading() {
        // THE CROSS-PORT PIN. Commit font_size 24 on an Auto-leading element
        // in the sequence the renderer uses (set field -> post_write ->
        // apply), then clear the selection: with nothing selected the panel
        // has no element to pull from and the Leading FIELD reads stored
        // state (dock_panel's no-selection branch), so both ports must hold
        // 28.8. Paired with Swift's
        // `fontSizeCommitThenDeselectShowsTheBumpedAutoLeading`.
        //
        // Spelled as `24.0 * 1.2` rather than 28.8 because both ports
        // evaluate that product in IEEE double and land on the same bits; the
        // pin is that they agree.
        let mut st = state_with_element(Element::Text(text12()), true);
        st.character_panel.font_size = 24.0;
        st.character_panel.leading = 14.4;
        st.character_panel_post_write("font_size");
        st.apply_character_panel_to_selection("font_size");
        // The apply is field-scoped, so Auto survives on the element itself.
        let t = match st.tab().unwrap().model.document().get_element(&vec![0, 0]) {
            Some(Element::Text(t)) => t.clone(),
            _ => panic!("expected a Text at [0, 0]"),
        };
        assert_eq!(t.font_size, 24.0);
        assert_eq!(t.line_height, "", "Auto is an ABSENT line-height");
        // Now the selection clears — the display falls back to stored state.
        // A selection-only write is not an undoable edit, so it goes through
        // the unbracketed setter (see `Model::set_document`'s guard).
        let mut doc = st.tab().unwrap().model.document().clone();
        doc.selection.clear();
        st.tabs[st.active_tab].model.set_document_unbracketed(
            doc, crate::document::model::NonUndoableIntent::Selection);
        assert!(!st.character_element_has_auto_leading(),
                "no selection means no element to pull from");
        assert_eq!(st.character_panel.leading, 24.0 * 1.2);
    }

    // ── the leading-clear path equals an ABSENT leading ──────────
    #[test]
    fn clearing_leading_restores_auto_from_the_elements_own_size() {
        // The nullable length_input clear sets panel.leading to the
        // element's Auto value; the Leading group then recognises it as
        // Auto and writes the empty attribute. Reading the ELEMENT's size
        // (not the panel's) is what makes this port's cleared leading equal
        // to the absent leading Swift and the reference can represent: the
        // panel here sits at its stale 12pt default while the element is
        // 30pt with an explicit 40pt line-height.
        let mut t = text12();
        t.font_size = 30.0;
        t.line_height = "40pt".into();
        let mut st = state_with_element(Element::Text(t), true);
        assert_eq!(st.character_panel.font_size, 12.0, "panel size is stale");
        st.character_panel.leading = st.character_auto_leading();
        assert_eq!(st.character_panel.leading, 36.0, "= the ELEMENT's 30 x 1.2");
        st.apply_character_panel_to_selection("leading");
        assert_eq!(get_text(&st).line_height, "",
                   "a cleared leading restores Auto, not the panel's 14.4pt");
    }

    #[test]
    fn auto_leading_falls_back_to_the_panel_when_no_text_is_selected() {
        let st = state_with_element(Element::Text(text12()), false);
        assert_eq!(st.character_element_font_size(), None);
        assert_eq!(st.character_auto_leading(), 12.0 * 1.2);
    }

    // ── the per-range route (M1: Swift gated this, Rust did not) ──
    //
    // The range route composes build_panel_full_overrides ->
    // cp_with_element_siblings -> restrict_tspan_overrides ->
    // apply_overrides_to_tspan_range_with_elem. These tests drive it through
    // a REAL edit session so the composition is what is gated, not a
    // hand-rebuilt imitation of it. Mirrors Swift's
    // charRangeEditWritesOnlyTheEditedGroupOntoTheRange.

    /// A 5-char "hello" Text at (100, 100) with a live Type session whose
    /// selection covers `[lo, hi)`.
    fn state_with_text_range(t: TextElem, lo: usize, hi: usize) -> AppState {
        use crate::tools::tool::ToolKind;
        let mut st = state_with_element(Element::Text(t), true);
        st.active_tool = ToolKind::Type;
        {
            let tab = &mut st.tabs[0];
            // Identity view transform so a canvas click maps to the same
            // document point the element was built at.
            tab.model.zoom_level = 1.0;
            tab.model.view_offset_x = 0.0;
            tab.model.view_offset_y = 0.0;
            let (model, tools) = (&mut tab.model, &mut tab.tools);
            let tool = tools.get_mut(&ToolKind::Type).unwrap();
            // Click into the element to open a session, then extend the
            // caret into a range.
            tool.on_press(model, 105.0, 105.0, false, false);
            tool.on_release(model, 105.0, 105.0, false, false);
            let session = tool.edit_session_mut()
                .expect("clicking existing text opens a session");

            session.set_insertion(lo, false);
            session.set_insertion(hi, true);
            assert_eq!(session.selection_range(), (lo, hi));
        }
        st
    }

    fn text_hello_at_100() -> TextElem {
        TextElem::from_string(
            100.0, 100.0, "hello", "Georgia", 30.0,
            "bold", "italic", "none", 0.0, 0.0,
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        )
    }

    #[test]
    fn a_range_tracking_edit_writes_only_the_tracking_onto_the_range() {
        let mut st = state_with_text_range(text_hello_at_100(), 1, 4);
        st.character_panel.tracking = 50.0;
        st.apply_character_panel_to_selection("tracking");
        let t = get_text(&st);
        let ranged = t.tspans.iter().find(|s| s.content == "ell")
            .expect("the range was split out");
        assert_eq!(ranged.letter_spacing, Some(0.05), "the edited field lands");
        // ...and NOTHING else: the panel's 12pt sans-serif Regular must not
        // have landed as a tspan override on the range.
        assert!(ranged.font_family.is_none(), "family must not be stamped");
        assert!(ranged.font_size.is_none(), "size must not be stamped");
        assert!(ranged.font_weight.is_none(), "weight must not be stamped");
        assert!(ranged.text_decoration.is_none(), "decoration must not be stamped");
        assert!(ranged.line_height.is_none(), "leading must not be stamped");
        assert!(ranged.text_transform.is_none(), "case must not be stamped");
        // The element level is untouched either way.
        assert_eq!(t.font_family, "Georgia");
        assert_eq!(t.font_size, 30.0);
    }

    /// Row 533 (TYPE_TOOL.md, Other commands while typing): a panel's write to
    /// the letters being edited keeps typing open and is a step of its own.
    #[test]
    fn a_character_write_while_typing_keeps_it_open_and_is_its_own_step() {
        use crate::tools::tool::{KeyMods, ToolKind};
        let mut st = state_with_text_range(text_hello_at_100(), 5, 5);
        let key = |st: &mut AppState, k: &str, shift: bool| {
            let tab = &mut st.tabs[0];
            tab.tools.get_mut(&ToolKind::Type).unwrap().on_key_event(&mut tab.model, k, KeyMods { shift, ..Default::default() });
        };
        key(&mut st, "X", false);
        key(&mut st, "ArrowLeft", true);
        st.character_panel.tracking = 50.0;
        st.apply_character_panel_to_selection("tracking");
        assert!(st.is_typing(), "the panel wrote into the session");
        key(&mut st, "ArrowRight", false);
        key(&mut st, "Y", false);
        key(&mut st, "Escape", false);
        let tracked = |st: &AppState| get_text(st).tspans.iter().any(|s| s.letter_spacing == Some(0.05));
        let mut steps = vec![(get_text(&st).content(), tracked(&st))];
        while st.tabs[0].model.can_undo() {
            st.tabs[0].model.undo();
            steps.push((get_text(&st).content(), tracked(&st)));
        }
        let want = [("helloXY", true), ("helloX", true), ("helloX", false), ("hello", false)];
        assert_eq!(steps, want.map(|(t, b)| (t.to_string(), b)));
    }

    #[test]
    fn a_range_decoration_edit_keeps_the_elements_strikethrough() {
        // The sibling rule reaches the per-range route too: the element is
        // struck through, the panel's strikethrough flag is false, and
        // underlining the range must not drop the line-through.
        let mut base = text_hello_at_100();
        base.text_decoration = "line-through".into();
        let mut st = state_with_text_range(base, 1, 4);
        st.character_panel.underline = true;
        st.apply_character_panel_to_selection("underline");
        let t = get_text(&st);
        let ranged = t.tspans.iter().find(|s| s.content == "ell").unwrap();
        let mut toks = ranged.text_decoration.clone()
            .expect("the range carries an explicit decoration");
        toks.sort();
        assert_eq!(toks, vec!["line-through".to_string(), "underline".to_string()]);
    }

    #[test]
    fn a_range_edit_of_a_group_with_no_tspan_field_writes_nothing() {
        // Tspan carries no kerning mode, so a per-range Kerning edit can
        // express nothing — and must not push an undo step that changes
        // nothing (the same clause a UI-only field gets).
        let mut st = state_with_text_range(text_hello_at_100(), 1, 4);
        let before = get_text(&st);
        st.character_panel.kerning = "Optical".into();
        st.apply_character_panel_to_selection("kerning");
        let t = get_text(&st);
        assert_eq!(t.tspans.len(), before.tspans.len(),
                   "the range must not even be split");
        assert_eq!(t.kerning, "", "and the element is not written either");
        assert!(!st.tabs[st.active_tab].model.can_undo(),
                "a group with no tspan field pushes no undo step");
    }

    #[test]
    fn writes_tspan_field_is_false_for_exactly_the_three_unrepresentable_groups() {
        use CharacterEditGroup as G;
        for group in [G::Kerning, G::VerticalScale, G::HorizontalScale] {
            assert!(!group.writes_tspan_field(), "{group:?}");
        }
        for field in ["font_family", "style_name", "font_size", "leading",
                      "tracking", "baseline_shift", "superscript", "subscript",
                      "character_rotation", "all_caps", "small_caps",
                      "underline", "strikethrough", "language",
                      "anti_aliasing"] {
            let group = CharacterEditGroup::from_field(field).unwrap();
            assert!(group.writes_tspan_field(), "{field}");
        }
    }

    #[test]
    fn restrict_tspan_overrides_keeps_exactly_its_own_groups_fields() {
        // The clear list is hand-written, so it is pinned field by field
        // against the group table: for every group, restricting a template
        // with EVERY field set must leave set exactly the fields that group
        // owns at tspan level.
        use crate::geometry::tspan::Tspan;
        let full = || {
            let mut t = Tspan::default_tspan();
            t.font_family = Some("Georgia".into());
            t.font_size = Some(30.0);
            t.font_weight = Some("bold".into());
            t.font_style = Some("italic".into());
            t.line_height = Some(40.0);
            t.letter_spacing = Some(0.08);
            t.baseline_shift = Some(4.0);
            t.rotate = Some(15.0);
            t.text_transform = Some("uppercase".into());
            t.font_variant = Some("small-caps".into());
            t.text_decoration = Some(vec!["underline".into()]);
            t.xml_lang = Some("fr".into());
            t.jas_aa_mode = Some("Crisp".into());
            t
        };
        let set_fields = |t: &Tspan| -> Vec<&'static str> {
            let mut out = vec![];
            if t.font_family.is_some() { out.push("font_family"); }
            if t.font_size.is_some() { out.push("font_size"); }
            if t.font_weight.is_some() { out.push("font_weight"); }
            if t.font_style.is_some() { out.push("font_style"); }
            if t.line_height.is_some() { out.push("line_height"); }
            if t.letter_spacing.is_some() { out.push("letter_spacing"); }
            if t.baseline_shift.is_some() { out.push("baseline_shift"); }
            if t.rotate.is_some() { out.push("rotate"); }
            if t.text_transform.is_some() { out.push("text_transform"); }
            if t.font_variant.is_some() { out.push("font_variant"); }
            if t.text_decoration.is_some() { out.push("text_decoration"); }
            if t.xml_lang.is_some() { out.push("xml_lang"); }
            if t.jas_aa_mode.is_some() { out.push("jas_aa_mode"); }
            out
        };
        let cases: &[(&str, &[&str])] = &[
            ("font_family", &["font_family"]),
            ("style_name", &["font_weight", "font_style"]),
            ("font_size", &["font_size"]),
            ("leading", &["line_height"]),
            ("tracking", &["letter_spacing"]),
            ("baseline_shift", &["baseline_shift"]),
            ("superscript", &["baseline_shift"]),
            ("subscript", &["baseline_shift"]),
            ("character_rotation", &["rotate"]),
            ("all_caps", &["text_transform", "font_variant"]),
            ("small_caps", &["text_transform", "font_variant"]),
            ("underline", &["text_decoration"]),
            ("strikethrough", &["text_decoration"]),
            ("language", &["xml_lang"]),
            ("anti_aliasing", &["jas_aa_mode"]),
            // The three with no tspan representation clear everything.
            ("kerning", &[]),
            ("vertical_scale", &[]),
            ("horizontal_scale", &[]),
        ];
        for (field, want) in cases {
            let group = CharacterEditGroup::from_field(field).unwrap();
            let mut t = full();
            group.restrict_tspan_overrides(&mut t);
            assert_eq!(set_fields(&t), want.to_vec(), "{field}");
        }
    }

    #[test]
    fn sibling_normalization_agrees_with_the_law() {
        // ONE rule, two representations. `cp_with_element_siblings` exists
        // because the tspan builders read panel state instead of a base, so
        // it must be exactly the law's own sibling read: normalising the
        // panel first may never change the law's answer.
        let rich = character_attrs_for!(rich_text());
        let bases = [
            rich.clone(),
            CharacterAttrs { text_decoration: "line-through".into(), ..rich.clone() },
            CharacterAttrs { text_decoration: "line-through underline".into(), ..rich.clone() },
            CharacterAttrs { text_transform: String::new(),
                             font_variant: "small-caps".into(), ..rich.clone() },
            CharacterAttrs { baseline_shift: "super".into(), ..rich.clone() },
            CharacterAttrs { baseline_shift: "sub".into(), ..rich.clone() },
            CharacterAttrs { baseline_shift: String::new(), ..rich.clone() },
        ];
        let fields = ["all_caps", "small_caps", "underline", "strikethrough",
                      "baseline_shift", "superscript", "subscript",
                      "font_family", "leading", "tracking"];
        for base in &bases {
            for field in fields {
                let group = CharacterEditGroup::from_field(field).unwrap();
                for flag in [false, true] {
                    let mut cp = CharacterPanelState::default();
                    cp.all_caps = flag;
                    cp.small_caps = flag;
                    cp.underline = flag;
                    cp.strikethrough = flag;
                    cp.superscript = flag;
                    cp.subscript = flag;
                    cp.baseline_shift = if flag { 3.0 } else { 0.0 };
                    let direct = character_with_group(base.clone(), &cp, group);
                    let normalized = cp_with_element_siblings(&cp, base, group);
                    let via = character_with_group(base.clone(), &normalized, group);
                    assert_eq!(direct, via,
                               "{field} (flag={flag}) disagrees for {base:?}");
                }
            }
        }
    }

    #[test]
    fn foreign_values_agree_across_all_three_routes() {
        let raw = include_str!(concat!("../../../test_fixtures/", "character_apply/panel_edit_routes.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid panel_edit_routes.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 21);

        for c in cases {
            let name = c["name"].as_str().unwrap();
            let route = c["route"].as_str().unwrap();
            let field = c["field"].as_str().unwrap();
            let group = CharacterEditGroup::from_field(field).expect(name);

            let mut t = rich_text();
            t.text_decoration = String::new();
            t.text_transform = String::new();
            t.font_variant = String::new();
            t.baseline_shift = String::new();
            t.letter_spacing = String::new();
            t.line_height = String::new();
            t.rotate = String::new();
            t.aa_mode = String::new();
            t.font_family = "Helvetica".into();
            t.font_size = 12.0;
            t.font_weight = "normal".into();
            t.font_style = "normal".into();
            t.xml_lang = String::new();
            if let Some(b) = c["base"].as_object() {
                if let Some(v) = b.get("text_decoration").and_then(|v| v.as_str()) { t.text_decoration = v.into(); }
                if let Some(v) = b.get("text_transform").and_then(|v| v.as_str()) { t.text_transform = v.into(); }
                if let Some(v) = b.get("font_variant").and_then(|v| v.as_str()) { t.font_variant = v.into(); }
                if let Some(v) = b.get("baseline_shift").and_then(|v| v.as_str()) { t.baseline_shift = v.into(); }
                if let Some(v) = b.get("letter_spacing").and_then(|v| v.as_str()) { t.letter_spacing = v.into(); }
            }
            let elem = Element::Text(t);
            let base = character_attrs_of(&elem).unwrap();

            let mut cp = CharacterPanelState::default();
            cp.font_family = "Helvetica".into();
            cp.style_name = "Regular".into();
            cp.font_size = 12.0;
            cp.leading = 12.0 * 1.2;
            cp.language = String::new();
            cp.anti_aliasing = "Sharp".into();
            if let Some(p) = c["panel"].as_object() {
                if let Some(v) = p.get("font_size").and_then(|v| v.as_f64()) { cp.font_size = v; }
                if let Some(v) = p.get("tracking").and_then(|v| v.as_f64()) { cp.tracking = v; }
                if let Some(v) = p.get("underline").and_then(|v| v.as_bool()) { cp.underline = v; }
                if let Some(v) = p.get("strikethrough").and_then(|v| v.as_bool()) { cp.strikethrough = v; }
                if let Some(v) = p.get("all_caps").and_then(|v| v.as_bool()) { cp.all_caps = v; }
                if let Some(v) = p.get("small_caps").and_then(|v| v.as_bool()) { cp.small_caps = v; }
                if let Some(v) = p.get("superscript").and_then(|v| v.as_bool()) { cp.superscript = v; }
                if let Some(v) = p.get("subscript").and_then(|v| v.as_bool()) { cp.subscript = v; }
                if let Some(v) = p.get("baseline_shift").and_then(|v| v.as_f64()) { cp.baseline_shift = v; }
            }
            let norm_cp = cp_with_element_siblings(&cp, &base, group);

            if route == "range" {
                let mut ov = build_panel_full_overrides_with_base(&norm_cp, Some(&base));
                group.restrict_tspan_overrides(&mut ov);
                if let Some(want) = c.get("expect_text_decoration").and_then(|v| v.as_array()) {
                    let w: Vec<String> = want.iter().map(|x| x.as_str().unwrap().to_string()).collect();
                    assert_eq!(ov.text_decoration, Some(w), "{name}: range text_decoration");
                }
                if let Some(want) = c.get("expect_text_transform").and_then(|v| v.as_str()) {
                    assert_eq!(ov.text_transform.as_deref(), Some(want), "{name}: range text_transform");
                }
                if let Some(want) = c.get("expect_font_variant").and_then(|v| v.as_str()) {
                    assert_eq!(ov.font_variant.as_deref(), Some(want), "{name}: range font_variant");
                }
                if let Some(want) = c.get("expect_letter_spacing").and_then(|v| v.as_f64()) {
                    let got = ov.letter_spacing.unwrap_or_else(|| panic!("{name}: expected Some letter_spacing"));
                    assert!((got - want).abs() <= 1e-12, "{name}: range letter_spacing got={got} want={want}");
                    if want == 0.0 {
                        assert!(got.is_sign_positive(), "{name}: range letter_spacing should be +0.0");
                    }
                }
                if c.get("expect_letter_spacing_none").and_then(|v| v.as_bool()) == Some(true) {
                    assert_eq!(ov.letter_spacing, None, "{name}: range letter_spacing should stay None");
                }
                if let Some(want) = c.get("expect_baseline_shift").and_then(|v| v.as_f64()) {
                    let got = ov.baseline_shift.unwrap_or_else(|| panic!("{name}: expected Some baseline_shift"));
                    assert!((got - want).abs() <= 1e-12, "{name}: range baseline_shift got={got} want={want}");
                }
                if c.get("expect_baseline_shift_none").and_then(|v| v.as_bool()) == Some(true) {
                    assert_eq!(ov.baseline_shift, None, "{name}: range baseline_shift should stay None");
                }
            } else {
                let tpl = build_panel_pending_template(&norm_cp, &elem);
                if c.get("expect_template_none").and_then(|v| v.as_bool()) == Some(true) {
                    assert!(tpl.is_none(), "{name}: expected None template, got {tpl:?}");
                    continue;
                }
                let tpl = tpl.unwrap_or_else(|| panic!("{name}: expected Some template"));
                if let Some(want) = c.get("expect_font_size").and_then(|v| v.as_f64()) {
                    assert_eq!(tpl.font_size, Some(want), "{name}: caret font_size");
                }
                if let Some(want) = c.get("expect_text_decoration").and_then(|v| v.as_array()) {
                    let w: Vec<String> = want.iter().map(|x| x.as_str().unwrap().to_string()).collect();
                    assert_eq!(tpl.text_decoration, Some(w), "{name}: caret text_decoration");
                }
                if c.get("expect_text_decoration_none").and_then(|v| v.as_bool()) == Some(true) {
                    assert_eq!(tpl.text_decoration, None, "{name}: caret text_decoration should stay None");
                }
                if let Some(want) = c.get("expect_text_transform").and_then(|v| v.as_str()) {
                    assert_eq!(tpl.text_transform.as_deref(), Some(want), "{name}: caret text_transform");
                }
                if c.get("expect_text_transform_none").and_then(|v| v.as_bool()) == Some(true) {
                    assert_eq!(tpl.text_transform, None, "{name}: caret text_transform should stay None");
                }
                if let Some(want) = c.get("expect_font_variant").and_then(|v| v.as_str()) {
                    assert_eq!(tpl.font_variant.as_deref(), Some(want), "{name}: caret font_variant");
                }
                if c.get("expect_font_variant_none").and_then(|v| v.as_bool()) == Some(true) {
                    assert_eq!(tpl.font_variant, None, "{name}: caret font_variant should stay None");
                }
                if let Some(want) = c.get("expect_letter_spacing").and_then(|v| v.as_f64()) {
                    let got = tpl.letter_spacing.unwrap_or_else(|| panic!("{name}: expected Some letter_spacing"));
                    assert!((got - want).abs() <= 1e-12, "{name}: caret letter_spacing got={got} want={want}");
                    if want == 0.0 {
                        assert!(got.is_sign_positive(), "{name}: caret letter_spacing should be +0.0");
                    }
                }
                if c.get("expect_letter_spacing_none").and_then(|v| v.as_bool()) == Some(true) {
                    assert_eq!(tpl.letter_spacing, None, "{name}: caret letter_spacing should stay None");
                }
                if let Some(want) = c.get("expect_baseline_shift").and_then(|v| v.as_f64()) {
                    let got = tpl.baseline_shift.unwrap_or_else(|| panic!("{name}: expected Some baseline_shift"));
                    assert!((got - want).abs() <= 1e-12, "{name}: caret baseline_shift got={got} want={want}");
                }
                if c.get("expect_baseline_shift_none").and_then(|v| v.as_bool()) == Some(true) {
                    assert_eq!(tpl.baseline_shift, None, "{name}: caret baseline_shift should stay None");
                }
            }
        }
    }

    /// A piece of `panel_presses.json` as a tspan, and back.
    fn piece_from(v: &serde_json::Value) -> crate::geometry::tspan::Tspan {
        let word = |k: &str| v[k].as_str().map(String::from);
        crate::geometry::tspan::Tspan {
            content: word("content").unwrap(),
            font_family: word("font_family"), font_size: v["font_size"].as_f64(),
            font_weight: word("font_weight"), font_style: word("font_style"),
            text_decoration: v["text_decoration"].as_array()
                .map(|a| a.iter().map(|t| t.as_str().unwrap().into()).collect()),
            text_transform: word("text_transform"), font_variant: word("font_variant"),
            baseline_shift: v["baseline_shift"].as_f64(), line_height: v["line_height"].as_f64(),
            letter_spacing: v["letter_spacing"].as_f64(), rotate: v["rotate"].as_f64(),
            xml_lang: word("xml_lang"), jas_aa_mode: word("jas_aa_mode"),
            ..crate::geometry::tspan::Tspan::default_tspan()
        }
    }

    fn piece_to(t: &crate::geometry::tspan::Tspan) -> serde_json::Value {
        let all = serde_json::json!({
            "content": t.content, "font_family": t.font_family, "font_size": t.font_size,
            "font_weight": t.font_weight, "font_style": t.font_style,
            "text_decoration": t.text_decoration, "text_transform": t.text_transform,
            "font_variant": t.font_variant, "baseline_shift": t.baseline_shift,
            "line_height": t.line_height, "letter_spacing": t.letter_spacing,
            "rotate": t.rotate, "xml_lang": t.xml_lang, "jas_aa_mode": t.jas_aa_mode,
        });
        all.as_object().unwrap().iter().filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k.clone(), v.clone())).collect::<serde_json::Map<_, _>>().into()
    }

    /// The shared presses on a part of a text (rows 909, 910): the panel's
    /// store at its defaults, each field committed as a widget commits it, in
    /// a real typing session. Every case is asked before the first is told.
    #[test]
    fn presses_on_a_part_of_a_text_follow_the_shared_cases() {
        use crate::tools::tool::{KeyMods, ToolKind};
        let raw = include_str!(concat!("../../../test_fixtures/", "character_apply/panel_presses.json"));
        let data: serde_json::Value = serde_json::from_str(raw).unwrap();
        let cases = data["cases"].as_array().unwrap();
        assert!(cases.len() >= 17);
        let mut wrong = vec![];
        for c in cases {
            let mut t = text_hello_at_100();
            t.font_family = "Helvetica".into();
            t.font_weight = "normal".into();
            t.font_style = "normal".into();
            for (k, v) in c["text"].as_object().unwrap() {
                let v = v.as_str().unwrap().to_string();
                match k.as_str() {
                    "font_family" => t.font_family = v,
                    "font_weight" => t.font_weight = v,
                    "text_decoration" => t.text_decoration = v,
                    "baseline_shift" => t.baseline_shift = v,
                    "rotate" => t.rotate = v,
                    "xml_lang" => t.xml_lang = v,
                    other => panic!("a text setting this runner does not read: {other}"),
                }
            }
            t.tspans = c["pieces"].as_array().unwrap().iter().enumerate()
                .map(|(i, p)| crate::geometry::tspan::Tspan { id: i as u32, ..piece_from(p) }).collect();
            let at = |v: &serde_json::Value| v.as_u64().unwrap() as usize;
            let (lo, hi) = match c["range"].as_array() {
                Some(r) => (at(&r[0]), at(&r[1])),
                None => (at(&c["caret"]), at(&c["caret"])),
            };
            let mut st = state_with_text_range(t, lo, hi);
            for press in c["presses"].as_array().unwrap() {
                let (field, value) = (press[0].as_str().unwrap(), &press[1]);
                if value.is_null() {
                    // The cleared Leading field, as the input clears it.
                    st.character_panel.leading = st.character_auto_leading();
                    st.apply_character_panel_to_selection(field);
                } else {
                    crate::interpreter::renderer::commit_panel_field(
                        &mut st, Some(crate::workspace::workspace::PanelKind::Character), field, value);
                }
            }
            if let Some(letters) = c["type"].as_str() {
                let tab = &mut st.tabs[0];
                tab.tools.get_mut(&ToolKind::Type).unwrap()
                    .on_key_event(&mut tab.model, letters, KeyMods::default());
            }
            let got: serde_json::Value = get_text(&st).tspans.iter().map(piece_to).collect();
            if got != c["expected"] {
                wrong.push(format!("{}\n   got  {got}\n   want {}", c["name"], c["expected"]));
            }
        }
        assert!(wrong.is_empty(), "{} of {} cases:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
    }

    #[test]
    fn a_ui_only_field_pushes_no_undo_step() {
        // The clause the reference and Swift both gate and Rust did not: a
        // field owning no element attribute must not reach the document AT
        // ALL — not even as an undo step that changes nothing.
        let rich = rich_text();
        let mut st = state_with_element(Element::Text(rich.clone()), true);
        // Panel state deliberately loaded with values that WOULD clobber.
        st.character_panel.font_family = "Arial".into();
        st.character_panel.all_caps = true;
        for field in ["snap_baseline", "snap_x_height", "snap_glyph_bounds",
                      "snap_proximity_guides", "snap_angular_guides",
                      "snap_anchor_point", "snap_to_glyph_visible",
                      "touch_type_enabled", "in_menu_font_previews"] {
            st.apply_character_panel_to_selection(field);
            assert_eq!(get_text(&st).font_family, rich.font_family, "{field}");
            assert_eq!(get_text(&st).text_transform, rich.text_transform, "{field}");
            assert!(!st.tabs[st.active_tab].model.can_undo(),
                    "{field} pushed an undo step");
        }
    }

    #[test]
    fn post_write_does_nothing_when_explicit_leading() {
        let mut t = text12();
        t.line_height = "20pt".into();
        let mut st = state_with_element(Element::Text(t), true);
        st.character_panel.font_size = 24.0;
        st.character_panel.leading = 20.0;
        st.character_panel_post_write("font_size");
        assert_eq!(st.character_panel.leading, 20.0);
    }
}

// ── Stroke panel apply-to-selection seam tests ───────────────────
//
// Cross-language-equivalent port of the canonical STROKE apply cases
// (panel field -> element stroke attribute). The Rust reference apply
// is `apply_stroke_panel_to_selection` (this file, ~1098): it takes the
// StrokePanelState + a selected stroked shape (Line/Path/Rect that HAS
// a Stroke) and writes the stroke attributes. These tests build a doc
// with a SELECTED stroked Line, set the panel fields, run apply, and
// assert the element's resulting stroke matches the SAME input->output
// values used by every app.
//
// NOTE on `weight`: Weight is NOT a field on StrokePanelState. The apply
// reads the width from `tab.model.default_stroke.width` (the weight
// input pushes the value there, per set_stroke_field / build_live_panel_
// overrides). So `weight = 2.5 -> stroke.width == 2.5` is driven by
// seeding `default_stroke` at 2.5 before apply, mirroring the runtime.
//
// The SYNC/read side (element -> panel weight/cap/join reflection) is
// already covered in dock_panel.rs `stroke_panel_override_tests`
// (weight_from_selected_element / cap_join_from_selected_element via
// build_live_panel_overrides), so it is not duplicated here.
#[cfg(test)]
mod stroke_panel_apply_tests {
    use super::*;
    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{
        Arrowhead, ArrowAlign, Color, CommonProps, Element, LayerElem, LineCap,
        LineElem, LineJoin, Stroke, StrokeAlign,
    };

    /// A straight Line with a plain 1pt black stroke, selected in a
    /// single-layer document. Line/Path/Rect all route through
    /// `Element::stroke()` identically; Line keeps the fixture minimal.
    fn line_with_stroke() -> LineElem {
        LineElem {
            x1: 0.0, y1: 0.0, x2: 100.0, y2: 0.0,
            stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            width_points: Vec::new(),
            common: CommonProps::default(),
            stroke_gradient: None,
        }
    }

    fn state_with_element(elem: Element, selected: bool) -> AppState {
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(elem)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".into()), ..Default::default() },
            color: None,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: if selected {
                vec![ElementSelection::all(vec![0, 0])]
            } else {
                vec![]
            },
            ..Document::default()
        };
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        st
    }

    fn get_stroke(st: &AppState) -> Stroke {
        st.tab().unwrap().model.document()
            .get_element(&vec![0usize, 0]).unwrap()
            .stroke().cloned().expect("selected element has a stroke")
    }

    /// Build a default-panel state over a stroked Line, run the provided
    /// mutation on the Stroke panel, apply the named panel field's edit,
    /// and return the element stroke. `edited` is the panel field key the
    /// user just committed — the apply writes only that field's group.
    fn apply_and_get(edited: &str, modify: impl FnOnce(&mut StrokePanelState)) -> Stroke {
        let mut st = state_with_element(Element::Line(line_with_stroke()), true);
        modify(&mut st.stroke_panel);
        st.apply_stroke_panel_to_selection(edited);
        get_stroke(&st)
    }

    /// Same, but with `width` committed in the Weight input first.
    ///
    /// The committed weight lives on the PANEL state (`sp.weight`) — it used
    /// to be read back out of the tab / app default stroke, which made the
    /// edit a silent no-op whenever there was no default. The defaults are
    /// still seeded here because they are the new-element defaults the apply
    /// also updates.
    fn apply_with_width(width: f64, edited: &str,
                        modify: impl FnOnce(&mut StrokePanelState)) -> Stroke {
        let mut st = state_with_element(Element::Line(line_with_stroke()), true);
        if let Some(tab) = st.tabs.get_mut(st.active_tab) {
            tab.model.default_stroke = Some(Stroke::new(Color::BLACK, width));
        }
        st.app_default_stroke = Some(Stroke::new(Color::BLACK, width));
        st.stroke_panel.weight = width;
        modify(&mut st.stroke_panel);
        st.apply_stroke_panel_to_selection(edited);
        get_stroke(&st)
    }

    // ── weight -> stroke.width ───────────────────────────────────
    #[test]
    fn weight_2_5() {
        let s = apply_with_width(2.5, "weight", |_sp| {});
        assert_eq!(s.width, 2.5);
    }

    // ── cap -> linecap ───────────────────────────────────────────
    #[test]
    fn cap_round() {
        let s = apply_and_get("cap", |sp| sp.cap = "round".into());
        assert_eq!(s.linecap, LineCap::Round);
    }

    #[test]
    fn cap_square() {
        let s = apply_and_get("cap", |sp| sp.cap = "square".into());
        assert_eq!(s.linecap, LineCap::Square);
    }

    #[test]
    fn cap_butt_default() {
        let s = apply_and_get("cap", |sp| sp.cap = "butt".into());
        assert_eq!(s.linecap, LineCap::Butt);
    }

    // ── join -> linejoin ─────────────────────────────────────────
    #[test]
    fn join_round() {
        let s = apply_and_get("join", |sp| sp.join = "round".into());
        assert_eq!(s.linejoin, LineJoin::Round);
    }

    #[test]
    fn join_bevel() {
        let s = apply_and_get("join", |sp| sp.join = "bevel".into());
        assert_eq!(s.linejoin, LineJoin::Bevel);
    }

    #[test]
    fn join_miter_default() {
        let s = apply_and_get("join", |sp| sp.join = "miter".into());
        assert_eq!(s.linejoin, LineJoin::Miter);
    }

    // ── miter_limit ──────────────────────────────────────────────
    #[test]
    fn miter_limit_8() {
        let s = apply_and_get("miter_limit", |sp| sp.miter_limit = 8.0);
        assert_eq!(s.miter_limit, 8.0);
    }

    // ── align -> StrokeAlign ─────────────────────────────────────
    #[test]
    fn align_inside() {
        let s = apply_and_get("align_stroke", |sp| sp.align = "inside".into());
        assert_eq!(s.align, StrokeAlign::Inside);
    }

    #[test]
    fn align_outside() {
        let s = apply_and_get("align_stroke", |sp| sp.align = "outside".into());
        assert_eq!(s.align, StrokeAlign::Outside);
    }

    #[test]
    fn align_center_default() {
        let s = apply_and_get("align_stroke", |sp| sp.align = "center".into());
        assert_eq!(s.align, StrokeAlign::Center);
    }

    // ── dash pattern ─────────────────────────────────────────────
    #[test]
    fn dash_two_entries() {
        let s = apply_and_get("dashed", |sp| {
            sp.dashed = true;
            sp.dash_1 = 12.0;
            sp.gap_1 = 6.0;
        });
        assert_eq!(s.dash_array(), &[12.0, 6.0]);
    }

    #[test]
    fn dash_four_entries() {
        let s = apply_and_get("dashed", |sp| {
            sp.dashed = true;
            sp.dash_1 = 12.0;
            sp.gap_1 = 6.0;
            sp.dash_2 = Some(3.0);
            sp.gap_2 = Some(3.0);
        });
        assert_eq!(s.dash_array(), &[12.0, 6.0, 3.0, 3.0]);
    }

    #[test]
    fn dash_none_when_not_dashed() {
        let s = apply_and_get("dashed", |sp| {
            sp.dashed = false;
            // Even with residual dash values, dashed=false -> no pattern.
            sp.dash_1 = 12.0;
            sp.gap_1 = 6.0;
        });
        assert!(s.dash_array().is_empty(), "dash_array={:?}", s.dash_array());
        assert_eq!(s.dash_len, 0);
    }

    // ── arrowheads ───────────────────────────────────────────────
    #[test]
    fn start_arrowhead_simple_arrow() {
        let s = apply_and_get("start_arrowhead", |sp| sp.start_arrowhead = "simple_arrow".into());
        assert_eq!(s.start_arrow, Arrowhead::SimpleArrow);
    }

    #[test]
    fn end_arrowhead_none() {
        // Start picked first, then end explicitly "none" -> the start
        // arrow survives the second edit (one apply per commit, as the
        // two selects fire it).
        let mut st = state_with_element(Element::Line(line_with_stroke()), true);
        st.stroke_panel.start_arrowhead = "simple_arrow".into();
        st.apply_stroke_panel_to_selection("start_arrowhead");
        st.stroke_panel.end_arrowhead = "none".into();
        st.apply_stroke_panel_to_selection("end_arrowhead");
        let s = get_stroke(&st);
        assert_eq!(s.start_arrow, Arrowhead::SimpleArrow);
        assert_eq!(s.end_arrow, Arrowhead::None);
    }

    // ── optional extras (arrow scale / align / dash-anchor) ──────
    /// STROKEWIDTH: each arrowhead scale is its OWN group, so a start-scale
    /// edit writes the start scale and leaves the end scale as the element
    /// had it. This test previously asserted the opposite (both scales
    /// written from panel state), which is exactly the bug: an UNLINKED
    /// start-scale edit stamped the panel's end scale over the element's.
    #[test]
    fn start_arrowhead_scale_edit_writes_only_the_start_scale() {
        let element_end_scale = line_with_stroke().stroke.unwrap().end_arrow_scale;
        let s = apply_and_get("start_arrowhead_scale", |sp| {
            sp.start_arrowhead = "simple_arrow".into();
            sp.end_arrowhead = "simple_arrow".into();
            sp.start_arrowhead_scale = 150.0;
            sp.end_arrowhead_scale = 75.0;
        });
        assert_eq!(s.start_arrow_scale, 150.0);
        assert_eq!(s.end_arrow_scale, element_end_scale);
    }

    #[test]
    fn end_arrowhead_scale_edit_writes_only_the_end_scale() {
        let element_start_scale = line_with_stroke().stroke.unwrap().start_arrow_scale;
        let s = apply_and_get("end_arrowhead_scale", |sp| {
            sp.start_arrowhead_scale = 150.0;
            sp.end_arrowhead_scale = 75.0;
        });
        assert_eq!(s.end_arrow_scale, 75.0);
        assert_eq!(s.start_arrow_scale, element_start_scale);
    }

    #[test]
    fn arrow_align_center_at_end() {
        let s = apply_and_get("arrow_align", |sp| sp.arrow_align = "center_at_end".into());
        assert_eq!(s.arrow_align, ArrowAlign::CenterAtEnd);
    }

    #[test]
    fn arrow_align_tip_at_end_default() {
        let s = apply_and_get("arrow_align", |sp| sp.arrow_align = "tip_at_end".into());
        assert_eq!(s.arrow_align, ArrowAlign::TipAtEnd);
    }

    #[test]
    fn dash_align_anchors_flag() {
        let s = apply_and_get("dash_align_anchors", |sp| {
            sp.dashed = true;
            sp.dash_1 = 12.0;
            sp.gap_1 = 6.0;
            sp.dash_align_anchors = true;
        });
        assert!(s.dash_align_anchors);
    }

    // ── end-to-end: multi-field apply + no-op on empty selection ─
    #[test]
    fn combined_fields_apply_together() {
        // Four separate panel commits accumulate on the element: each
        // apply writes its own field and preserves the previous three.
        let mut st = state_with_element(Element::Line(line_with_stroke()), true);
        if let Some(tab) = st.tabs.get_mut(st.active_tab) {
            tab.model.default_stroke = Some(Stroke::new(Color::BLACK, 4.0));
        }
        st.app_default_stroke = Some(Stroke::new(Color::BLACK, 4.0));
        st.stroke_panel.weight = 4.0;
        st.apply_stroke_panel_to_selection("weight");
        st.stroke_panel.cap = "round".into();
        st.apply_stroke_panel_to_selection("cap");
        st.stroke_panel.join = "bevel".into();
        st.apply_stroke_panel_to_selection("join");
        st.stroke_panel.miter_limit = 8.0;
        st.apply_stroke_panel_to_selection("miter_limit");
        st.stroke_panel.align = "inside".into();
        st.apply_stroke_panel_to_selection("align_stroke");
        let s = get_stroke(&st);
        assert_eq!(s.width, 4.0);
        assert_eq!(s.linecap, LineCap::Round);
        assert_eq!(s.linejoin, LineJoin::Bevel);
        assert_eq!(s.miter_limit, 8.0);
        assert_eq!(s.align, StrokeAlign::Inside);
    }

    #[test]
    fn no_op_when_selection_empty() {
        // apply with an empty selection touches nothing and pushes no
        // undo step (mirrors the Character-panel no-op case).
        let mut st = state_with_element(Element::Line(line_with_stroke()), false);
        st.stroke_panel.cap = "round".into();
        st.apply_stroke_panel_to_selection("cap");
        let s = get_stroke(&st);
        assert_eq!(s.linecap, LineCap::Butt, "empty selection must not write");
        assert!(!st.tabs[st.active_tab].model.can_undo(),
                "no-op apply pushes no undo step");
    }
}

// ── STROKEWIDTH: a panel edit writes ONLY what the user touched ───
//
// The live bug (JYH, 2026-07-24): select a line with a 5pt stroke, pick
// an arrowhead in the Stroke panel -> the line snaps back to 1pt. The
// apply rebuilt the WHOLE stroke on every panel edit and took `width`
// from the app / tab DEFAULT stroke instead of the element, so any
// Stroke-panel control silently reset the selected element's weight.
// Cap / join had the same shape (the panel DISPLAYS them from the
// selected element via dock_panel::build_live_panel_overrides, but the
// apply re-imposed panel state), and dash / arrowheads / width profile
// were re-imposed from stale panel state on every unrelated edit.
//
// These pins hold the class rule: the edited field's group comes from
// the panel, EVERYTHING else is preserved from the element.
#[cfg(test)]
mod stroke_panel_field_scope_tests {
    use super::*;
    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{
        Arrowhead, ArrowAlign, Color, CommonProps, Element, LayerElem, LineCap,
        LineElem, LineJoin, Stroke, StrokeAlign, StrokeWidthPoint,
    };

    const RED: Color = Color::rgb(1.0, 0.0, 0.0);

    /// A stroke whose every panel-writable field is deliberately
    /// NON-default, so any clobber shows up as a diff.
    fn rich_stroke() -> Stroke {
        Stroke {
            color: RED,
            width: 5.0,
            linecap: LineCap::Round,
            linejoin: LineJoin::Bevel,
            miter_limit: 3.0,
            align: StrokeAlign::Inside,
            dash_pattern: [7.0, 3.0, 0.0, 0.0, 0.0, 0.0],
            dash_len: 2,
            dash_offset: 0.0,
            dash_align_anchors: true,
            start_arrow: Arrowhead::Circle,
            end_arrow: Arrowhead::Diamond,
            start_arrow_scale: 150.0,
            end_arrow_scale: 75.0,
            arrow_align: ArrowAlign::CenterAtEnd,
            opacity: 0.5,
        }
    }

    fn line(stroke: Stroke, width_points: Vec<StrokeWidthPoint>) -> Element {
        Element::Line(LineElem {
            x1: 0.0, y1: 0.0, x2: 100.0, y2: 0.0,
            stroke: Some(stroke),
            width_points,
            common: CommonProps::default(),
            stroke_gradient: None,
        })
    }

    /// One selected Line carrying `stroke`, with the app / tab default
    /// stroke left at plain 1pt black — the value the old apply stamped
    /// over the element's own width.
    fn state_with(stroke: Stroke) -> AppState {
        state_with_lines(vec![(stroke, Vec::new())])
    }

    /// N selected Lines, each with its own stroke and width profile.
    fn state_with_lines(specs: Vec<(Stroke, Vec<StrokeWidthPoint>)>) -> AppState {
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let n = specs.len();
        let layer = Element::Layer(LayerElem {
            children: specs.into_iter()
                .map(|(s, wp)| std::rc::Rc::new(line(s, wp)))
                .collect(),
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".into()), ..Default::default() },
            color: None,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: (0..n).map(|i| ElementSelection::all(vec![0, i])).collect(),
            ..Document::default()
        };
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        let plain = Stroke::new(Color::BLACK, 1.0);
        st.tabs[st.active_tab].model.default_stroke = Some(plain);
        st.app_default_stroke = Some(plain);
        st
    }

    fn stroke_at(st: &AppState, i: usize) -> Stroke {
        st.tab().unwrap().model.document()
            .get_element(&vec![0usize, i]).unwrap()
            .stroke().cloned().expect("element has a stroke")
    }

    fn width_points_at(st: &AppState, i: usize) -> Vec<StrokeWidthPoint> {
        match st.tab().unwrap().model.document().get_element(&vec![0usize, i]).unwrap() {
            Element::Line(l) => l.width_points.clone(),
            _ => panic!("expected a Line"),
        }
    }

    // ── (a) the exact repro: arrowhead edit keeps the 5pt weight ──
    #[test]
    fn arrowhead_edit_keeps_element_width() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.end_arrowhead = "simple_arrow".into();
        st.apply_stroke_panel_to_selection("end_arrowhead");
        let s = stroke_at(&st, 0);
        assert_eq!(s.end_arrow, Arrowhead::SimpleArrow, "the edit must land");
        assert_eq!(s.width, 5.0, "5pt line must STAY 5pt (the live bug)");
    }

    // ── (b) same for cap / join / dash / align edits ──────────────
    #[test]
    fn cap_edit_keeps_element_width() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.cap = "square".into();
        st.apply_stroke_panel_to_selection("cap");
        let s = stroke_at(&st, 0);
        assert_eq!(s.linecap, LineCap::Square);
        assert_eq!(s.width, 5.0);
    }

    #[test]
    fn join_edit_keeps_element_width() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.join = "round".into();
        st.apply_stroke_panel_to_selection("join");
        let s = stroke_at(&st, 0);
        assert_eq!(s.linejoin, LineJoin::Round);
        assert_eq!(s.width, 5.0);
    }

    #[test]
    fn dash_edit_keeps_element_width() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.dashed = true;
        st.stroke_panel.dash_1 = 4.0;
        st.stroke_panel.gap_1 = 2.0;
        st.apply_stroke_panel_to_selection("dash_1");
        let s = stroke_at(&st, 0);
        assert_eq!(s.dash_array(), &[4.0, 2.0]);
        assert_eq!(s.width, 5.0);
    }

    #[test]
    fn align_edit_keeps_element_width() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.align = "outside".into();
        st.apply_stroke_panel_to_selection("align_stroke");
        let s = stroke_at(&st, 0);
        assert_eq!(s.align, StrokeAlign::Outside);
        assert_eq!(s.width, 5.0);
    }

    #[test]
    fn profile_edit_keeps_element_width() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.profile = "taper_end".into();
        st.apply_stroke_panel_to_selection("profile");
        assert_eq!(stroke_at(&st, 0).width, 5.0);
        // The profile amplitude is derived from the ELEMENT's width.
        let wp = width_points_at(&st, 0);
        assert_eq!(wp.len(), 2);
        assert_eq!(wp[0].width_left, 2.5, "half of the element's 5pt");
    }

    #[test]
    fn arrow_scale_edit_keeps_element_width() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.start_arrowhead_scale = 200.0;
        st.stroke_panel.end_arrowhead_scale = 200.0;
        st.apply_stroke_panel_to_selection("start_arrowhead_scale");
        let s = stroke_at(&st, 0);
        assert_eq!(s.start_arrow_scale, 200.0);
        assert_eq!(s.width, 5.0);
    }

    // ── (c) the weight input still applies a new width ────────────
    #[test]
    fn weight_edit_applies_new_width() {
        let mut st = state_with(rich_stroke());
        // The weight input commits into the PANEL field, then re-applies
        // (renderer.rs `set_stroke_field`). It used to commit by writing the
        // tab / app default stroke width and the apply read it back from
        // there, so with no default the edit vanished.
        st.stroke_panel.weight = 9.0;
        st.apply_stroke_panel_to_selection("weight");
        assert_eq!(stroke_at(&st, 0).width, 9.0, "weight input must still apply");
        // ...and it must not disturb the rest of the element's stroke.
        assert_eq!(stroke_at(&st, 0).linecap, LineCap::Round);
        assert_eq!(stroke_at(&st, 0).dash_array(), &[7.0, 3.0]);
    }

    #[test]
    fn weight_edit_rescales_profile() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.profile = "taper_end".into();
        st.stroke_panel.weight = 8.0;
        st.apply_stroke_panel_to_selection("weight");
        let wp = width_points_at(&st, 0);
        assert_eq!(wp[0].width_left, 4.0, "profile follows the new weight");
    }

    // ── swap_fill_stroke: each selected element's own two paints ──
    //
    // The law is `element::swap_paint`'s, in the shared corpora
    // (operations/swap_paint.json, actions/color_actions.json). Here: the
    // key's and the arrows' door runs that action, and the two defaults, which
    // the swap used to stamp over the selection, neither decide nor move.
    fn state_for_swap() -> AppState {
        let mut st = state_with(rich_stroke());
        let rect = Element::Rect(crate::geometry::element::RectElem {
            x: 0.0, y: 0.0, width: 9.0, height: 9.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill { color: Color::from_hex("ff0000").unwrap(), opacity: 0.5 }),
            stroke: Some(rich_stroke()), common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        });
        let tab = st.tab_mut().unwrap();
        tab.model.default_fill = Some(Fill { color: Color::from_hex("00ff00").unwrap(), opacity: 0.25 });
        tab.model.default_stroke = Some(Stroke::new(Color::WHITE, 1.0));
        let mut doc = tab.model.document().replace_element(&vec![0, 0], rect);
        doc.selection = vec![ElementSelection::all(vec![0, 0])];
        tab.model.set_document_for_test(doc);
        st
    }

    #[test]
    fn a_swap_exchanges_the_elements_own_colours_and_leaves_the_defaults() {
        let mut st = state_for_swap();
        let before = st.tab().unwrap().model.document().layers.clone();
        st.swap_fill_stroke();
        let model = &st.tab().unwrap().model;
        let e = model.document().get_element(&vec![0, 0]).unwrap().clone();
        let rich = rich_stroke();
        assert_eq!(e.fill(), Some(&Fill { color: rich.color, opacity: 0.5 }), "the fill keeps its opacity");
        assert_eq!(e.stroke(), Some(&Stroke { color: Color::from_hex("ff0000").unwrap(), ..rich }), "the stroke all but its colour");
        assert_eq!(model.default_fill.map(|f| f.color.to_hex()).as_deref(), Some("00ff00"));
        assert_eq!(model.default_stroke, Some(Stroke::new(Color::WHITE, 1.0)));
        st.swap_fill_stroke();
        assert_eq!(st.tab().unwrap().model.document().layers, before, "a second press gives it back");
        for _ in 0..2 { st.tab_mut().unwrap().model.undo(); }
        assert_eq!(st.tab().unwrap().model.document().layers, before);
        assert!(!st.tab().unwrap().model.can_undo(), "one undo step a press");
    }

    #[test]
    fn a_swap_with_nothing_selected_exchanges_the_two_defaults() {
        let mut st = state_for_swap();
        let mut doc = st.tab().unwrap().model.document().clone();
        doc.selection.clear();
        st.tab_mut().unwrap().model.set_document_for_test(doc);
        let before = st.tab().unwrap().model.document().layers.clone();
        st.swap_fill_stroke();
        let model = &st.tab().unwrap().model;
        assert_eq!(model.default_fill, Some(Fill { color: Color::WHITE, opacity: 0.25 }), "the fill keeps its opacity");
        assert_eq!(model.default_stroke, Some(Stroke::new(Color::from_hex("00ff00").unwrap(), 1.0)));
        assert_eq!((&model.document().layers, model.can_undo()), (&before, false), "no edit of the document");
        // None changes places too.
        st.tab_mut().unwrap().model.default_fill = None;
        st.app_default_fill = None;
        st.swap_fill_stroke();
        let model = &st.tab().unwrap().model;
        assert_eq!((model.default_fill.map(|f| f.color.to_hex()).as_deref(), model.default_stroke), (Some("00ff00"), None));
    }

    /// STROKEWIDTH repair 3: the committed weight must apply even with NO
    /// default stroke (e.g. right after picking the None stroke swatch).
    /// The commit used to be written into the default stroke and read back
    /// from it, so `None` dropped it on the floor and typing a weight on a
    /// selected 5pt line was a SILENT no-op here while Swift, reading its
    /// panel-scope `weight` first, applied it — a live port divergence.
    #[test]
    fn weight_edit_applies_with_no_default_stroke() {
        let mut st = state_with(rich_stroke());
        if let Some(tab) = st.tabs.get_mut(st.active_tab) {
            tab.model.default_stroke = None;
        }
        st.app_default_stroke = None;
        st.stroke_panel.weight = 6.0;
        st.apply_stroke_panel_to_selection("weight");
        assert_eq!(stroke_at(&st, 0).width, 6.0,
                   "a committed weight must apply with no default stroke");
        // ...and the rest of the element's stroke is still untouched.
        assert_eq!(stroke_at(&st, 0).linecap, LineCap::Round);
        assert_eq!(stroke_at(&st, 0).dash_array(), &[7.0, 3.0]);
    }

    // ── (d) color / opacity preservation unchanged ────────────────
    #[test]
    fn edit_keeps_element_color_and_opacity() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.cap = "butt".into();
        st.apply_stroke_panel_to_selection("cap");
        let s = stroke_at(&st, 0);
        assert_eq!(s.color, RED);
        assert_eq!(s.opacity, 0.5);
    }

    // ── the rest of the class: every untouched field survives ─────
    #[test]
    fn arrowhead_edit_keeps_cap_join_and_miter() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.start_arrowhead = "square".into();
        st.apply_stroke_panel_to_selection("start_arrowhead");
        let s = stroke_at(&st, 0);
        assert_eq!(s.start_arrow, Arrowhead::Square);
        assert_eq!(s.linecap, LineCap::Round, "cap is displayed from the element");
        assert_eq!(s.linejoin, LineJoin::Bevel, "join is displayed from the element");
        assert_eq!(s.miter_limit, 3.0);
        assert_eq!(s.align, StrokeAlign::Inside);
    }

    #[test]
    fn cap_edit_keeps_dash_and_arrowheads() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.cap = "butt".into();
        st.apply_stroke_panel_to_selection("cap");
        let s = stroke_at(&st, 0);
        assert_eq!(s.linecap, LineCap::Butt);
        assert_eq!(s.dash_array(), &[7.0, 3.0], "dash survives a cap edit");
        assert!(s.dash_align_anchors);
        assert_eq!(s.start_arrow, Arrowhead::Circle);
        assert_eq!(s.end_arrow, Arrowhead::Diamond);
        assert_eq!(s.start_arrow_scale, 150.0);
        assert_eq!(s.end_arrow_scale, 75.0);
        assert_eq!(s.arrow_align, ArrowAlign::CenterAtEnd);
    }

    #[test]
    fn cap_edit_keeps_element_width_profile() {
        let taper = vec![
            StrokeWidthPoint { t: 0.0, width_left: 2.5, width_right: 2.5 },
            StrokeWidthPoint { t: 1.0, width_left: 0.0, width_right: 0.0 },
        ];
        let mut st = state_with_lines(vec![(rich_stroke(), taper.clone())]);
        st.stroke_panel.cap = "butt".into();
        st.apply_stroke_panel_to_selection("cap");
        assert_eq!(width_points_at(&st, 0).len(), taper.len(),
                   "a cap edit must not wipe a custom width profile");
    }

    // Multi-selection: each element keeps its OWN width / colour; only
    // the edited group is stamped across the selection.
    #[test]
    fn edit_keeps_each_elements_own_width() {
        let mut thin = rich_stroke();
        thin.width = 2.0;
        thin.color = Color::BLACK;
        let mut st = state_with_lines(vec![
            (rich_stroke(), Vec::new()),
            (thin, Vec::new()),
        ]);
        st.stroke_panel.end_arrowhead = "slash".into();
        st.apply_stroke_panel_to_selection("end_arrowhead");
        assert_eq!(stroke_at(&st, 0).end_arrow, Arrowhead::Slash);
        assert_eq!(stroke_at(&st, 1).end_arrow, Arrowhead::Slash);
        assert_eq!(stroke_at(&st, 0).width, 5.0);
        assert_eq!(stroke_at(&st, 1).width, 2.0, "sibling keeps its own width");
        assert_eq!(stroke_at(&st, 0).color, RED);
        assert_eq!(stroke_at(&st, 1).color, Color::BLACK);
    }

    // The new-element defaults must not inherit the selected element's
    // width / colour just because a panel field was edited.
    #[test]
    fn edit_does_not_move_new_element_defaults() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.cap = "square".into();
        st.apply_stroke_panel_to_selection("cap");
        let d = st.app_default_stroke.expect("app default stroke");
        assert_eq!(d.width, 1.0, "new-element default width must stay 1pt");
        assert_eq!(d.color, Color::BLACK, "default colour must stay black");
        assert_eq!(d.linecap, LineCap::Square, "the edited field DOES move it");
        let td = st.tab().unwrap().model.default_stroke.expect("tab default");
        assert_eq!(td.width, 1.0);
        assert_eq!(td.linecap, LineCap::Square);
    }

    // A key that owns no element attribute writes nothing.
    #[test]
    fn unknown_field_is_a_no_op() {
        let mut st = state_with(rich_stroke());
        st.apply_stroke_panel_to_selection("not_a_stroke_field");
        assert_eq!(stroke_at(&st, 0), rich_stroke());
        assert!(!st.tabs[st.active_tab].model.can_undo());
    }

    // ── the flat GLOBAL key form reaches the same group ───────────
    //
    // A YAML `set:` effect writes `stroke_cap` / `stroke_width`, not the
    // panel-scope `cap` / `weight`. The reference and Swift both normalize
    // in production; this port did the stripping inside its corpus arm, so
    // the corpus's three `*_global_key` vectors passed vacuously here while
    // production `from_field` still accepted panel keys only. These pins
    // hold the normalization where it belongs.
    #[test]
    fn from_field_accepts_the_flat_global_key_form() {
        for (global, panel) in [
            ("stroke_cap", "cap"),
            ("stroke_join", "join"),
            ("stroke_width", "weight"),
            ("stroke_align", "align_stroke"),
            ("stroke_dash_1", "dash_1"),
            ("stroke_start_arrowhead", "start_arrowhead"),
            ("stroke_end_arrowhead_scale", "end_arrowhead_scale"),
            ("stroke_profile_flipped", "profile_flipped"),
        ] {
            assert_eq!(StrokeEditGroup::from_field(global),
                       StrokeEditGroup::from_field(panel),
                       "'{}' must reach the same group as '{}'", global, panel);
            assert!(StrokeEditGroup::from_field(panel).is_some());
        }
        // The UI-only chain flag owns no group in either spelling.
        assert!(StrokeEditGroup::from_field("stroke_link_arrowhead_scale").is_none());
        assert!(StrokeEditGroup::from_field("link_arrowhead_scale").is_none());
    }

    #[test]
    fn apply_takes_the_global_weight_key() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.weight = 8.0;
        // `stroke_width` is what workspace/actions.yaml writes; it must
        // reach the width group and nothing else.
        st.apply_stroke_panel_to_selection("stroke_width");
        let s = stroke_at(&st, 0);
        assert_eq!(s.width, 8.0, "the global weight key must apply");
        assert_eq!(s.linecap, rich_stroke().linecap, "and nothing else moves");
        assert_eq!(s.dash_array(), rich_stroke().dash_array());
    }

    // The chain button is UI-only: it must not push a document edit.
    #[test]
    fn link_scales_toggle_is_a_no_op() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.link_arrowhead_scale = true;
        st.apply_stroke_panel_to_selection("link_arrowhead_scale");
        assert_eq!(stroke_at(&st, 0), rich_stroke());
        assert!(!st.tabs[st.active_tab].model.can_undo(),
                "toggling the chain pushes no undo step");
    }

    // ── the Color-panel twin: a colour pick is COLOUR-only ────────
    //
    // set_active_color used to stamp `Stroke::new(color, default_width)`
    // over the selection, so picking a stroke colour on a 5pt dashed
    // arrowheaded line left a plain 1pt stroke. Same class as the
    // Stroke-panel clobber, one panel over.
    const BLUE: Color = Color::rgb(0.0, 0.0, 1.0);

    /// The recent list holds one form, `#rrggbb` lowercase: a native commit
    /// (this) used to push bare `0000ff` while the YAML route pushed
    /// `#0000ff`, so `unique` kept both. A second, YAML-spelled push of the
    /// same colour moves it rather than adding a second entry.
    #[test]
    fn a_native_colour_commit_stores_the_one_recent_form() {
        let mut st = state_with(rich_stroke());
        st.set_active_color(BLUE);
        let recent = &st.tabs[st.active_tab].model.recent_colors;
        assert_eq!(recent.first().map(String::as_str), Some("#0000ff"));
        st.tabs[st.active_tab].model.push_recent_color("#0000FF".into(), true, Some(10));
        assert_eq!(st.tabs[st.active_tab].model.recent_colors, vec!["#0000ff".to_string()]);
    }

    #[test]
    fn stroke_color_pick_keeps_every_other_attribute() {
        let mut st = state_with(rich_stroke());
        st.fill_on_top = false;
        st.set_active_color(BLUE);
        let s = stroke_at(&st, 0);
        assert_eq!(s.color, BLUE, "the colour must land");
        assert_eq!(s.width, 5.0, "5pt line must STAY 5pt");
        assert_eq!(s.linecap, LineCap::Round);
        assert_eq!(s.linejoin, LineJoin::Bevel);
        assert_eq!(s.dash_array(), &[7.0, 3.0]);
        assert_eq!(s.start_arrow, Arrowhead::Circle);
        assert_eq!(s.end_arrow, Arrowhead::Diamond);
        assert_eq!(s.align, StrokeAlign::Inside);
        assert_eq!(s.opacity, 0.5, "stroke opacity preserved");
    }

    #[test]
    fn stroke_color_pick_live_keeps_every_other_attribute() {
        let mut st = state_with(rich_stroke());
        st.fill_on_top = false;
        st.set_active_color_live(BLUE);
        let s = stroke_at(&st, 0);
        assert_eq!(s.color, BLUE);
        assert_eq!(s.width, 5.0);
        assert_eq!(s.dash_array(), &[7.0, 3.0]);
        // Live drag stays off the undo stack.
        assert!(!st.tabs[st.active_tab].model.can_undo());
    }

    #[test]
    fn stroke_color_pick_keeps_each_elements_own_width() {
        let mut thin = rich_stroke();
        thin.width = 2.0;
        let mut st = state_with_lines(vec![
            (rich_stroke(), Vec::new()),
            (thin, Vec::new()),
        ]);
        st.fill_on_top = false;
        st.set_active_color(BLUE);
        assert_eq!(stroke_at(&st, 0).width, 5.0);
        assert_eq!(stroke_at(&st, 1).width, 2.0);
        assert_eq!(stroke_at(&st, 1).color, BLUE);
    }

    #[test]
    fn stroke_color_pick_keeps_default_attributes() {
        let mut st = state_with(rich_stroke());
        st.fill_on_top = false;
        // A panel-set default (round cap at 3pt) must survive a pick.
        let mut d = Stroke::new(Color::BLACK, 3.0);
        d.linecap = LineCap::Round;
        st.app_default_stroke = Some(d);
        st.tabs[st.active_tab].model.default_stroke = Some(d);
        st.set_active_color(BLUE);
        let ad = st.app_default_stroke.unwrap();
        assert_eq!(ad.color, BLUE);
        assert_eq!(ad.width, 3.0);
        assert_eq!(ad.linecap, LineCap::Round);
    }

    #[test]
    fn fill_color_pick_keeps_element_fill_opacity() {
        use crate::geometry::element::{Fill, RectElem};
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let mut fill = Fill::new(Color::rgb(1.0, 0.0, 0.0));
        fill.opacity = 0.25;
        let rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(fill), stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(rect)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
            color: None,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        };
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        st.fill_on_top = true;
        st.set_active_color(BLUE);
        let f = st.tab().unwrap().model.document()
            .get_element(&vec![0usize, 0]).unwrap()
            .fill().cloned().expect("fill");
        assert_eq!(f.color, BLUE);
        assert_eq!(f.opacity, 0.25, "fill opacity must survive a colour pick");
    }

    /// The D key, the toolbar's reset and the Color panel's (row 783) are the
    /// action `reset_fill_stroke`, as `workspace/shortcuts.yaml` says: the
    /// selection, both defaults and the panel, as ONE step.
    #[test]
    fn a_reset_is_the_yaml_action() {
        use crate::geometry::element::Fill;
        let mut st = state_with(rich_stroke());
        for (f, v) in [("cap", serde_json::json!("round")), ("join", serde_json::json!("bevel")),
                       ("dash_1", serde_json::json!(3.0)), ("dashed", serde_json::json!(true)),
                       ("weight", serde_json::json!(5.0))] {
            st.commit_stroke_field(f, &v);
        }
        st.fill_on_top = false;
        let before = st.tab().unwrap().model.document().clone();
        st.reset_fill_stroke_defaults();
        let plain = Stroke::new(Color::BLACK, 1.0);
        // The action names no opacity and no dash alignment, so a line keeps
        // its own of both.
        let own = rich_stroke();
        assert_eq!(stroke_at(&st, 0),
                   Stroke { dash_pattern: stroke_at(&st, 0).dash_pattern, opacity: own.opacity,
                            dash_align_anchors: own.dash_align_anchors, ..plain },
                   "the selected line");
        assert_eq!(stroke_at(&st, 0).dash_array(), &[] as &[f64], "without dashes");
        for (whose, d) in [("the document's", st.tab().unwrap().model.default_stroke), ("the app's", st.app_default_stroke)] {
            let d = d.expect(whose);
            assert_eq!(d.dash_array(), &[] as &[f64], "{whose}");
            assert_eq!(Stroke { dash_pattern: plain.dash_pattern, ..d }, plain, "{whose}");
        }
        assert_eq!(st.tab().unwrap().model.default_fill, Some(Fill::new(Color::WHITE)));
        assert_eq!(st.app_default_fill, Some(Fill::new(Color::WHITE)));
        let sp = &st.stroke_panel;
        assert_eq!((sp.cap.as_str(), sp.join.as_str(), sp.dashed, sp.dash_1, sp.weight),
                   ("butt", "miter", false, 12.0, 1.0), "the panel's own");
        assert!(st.fill_on_top, "the fill is in front");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(st.tab().unwrap().model.document().layers, before.layers, "one step");
    }

    // One panel edit = one undo step.
    #[test]
    fn edit_pushes_one_undo_step() {
        let mut st = state_with(rich_stroke());
        st.stroke_panel.cap = "butt".into();
        st.apply_stroke_panel_to_selection("cap");
        assert!(st.tabs[st.active_tab].model.can_undo());
        st.tabs[st.active_tab].model.undo();
        assert_eq!(stroke_at(&st, 0), rich_stroke(), "one undo restores it all");
    }

    // ── Row 623: per-range fill, Mixed summary, and Color panel over typed selection ──

    fn state_with_colored_text() -> AppState {
        use crate::geometry::element::{Fill, TextElem};
        use crate::geometry::tspan::{Tspan, TspanFill};
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let mut te = TextElem::from_string(
            100.0, 100.0, "Hello world", "sans-serif", 16.0, "normal", "normal", "none",
            0.0, 0.0, Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        );
        let mut t0 = Tspan::default_tspan();
        t0.id = 0;
        t0.content = "Hello ".into();
        let mut t1 = Tspan::default_tspan();
        t1.id = 1;
        t1.content = "world".into();
        t1.fill = Some(TspanFill::Paint(Fill::new(Color::rgb(1.0, 0.0, 0.0))));
        te.tspans = vec![t0, t1];
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Text(te))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
            color: None,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        };
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        st.fill_on_top = true;
        st
    }

    #[test]
    fn row623_colored_text_reports_mixed_and_whole_fill_clears_ranges() {
        use crate::document::controller::FillSummary;
        let mut st = state_with_colored_text();
        assert_eq!(st.active_fill_summary(), FillSummary::Mixed);
        let (fill_val, _) = crate::workspace::dock_panel::live_fill_stroke_values(&st);
        assert!(fill_val.is_none(), "Mixed must publish None so panel sees Mixed");

        // Choosing a fill for the whole text clears all per-tspan overrides and merges.
        st.set_active_color(BLUE);
        assert_eq!(
            st.active_fill_summary(),
            FillSummary::Uniform(Some(Fill::new(BLUE)))
        );
        let Element::Text(te) = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap() else {
            panic!("expected Text");
        };
        assert_eq!(te.fill, Some(Fill::new(BLUE)));
        assert_eq!(te.tspans.len(), 1);
        assert_eq!(te.tspans[0].content, "Hello world");
        assert_eq!(te.tspans[0].fill, None);
    }

    #[test]
    fn row623_color_panel_menu_invert_and_complement_act_per_range() {
        use crate::geometry::tspan::TspanFill;
        use crate::workspace::workspace::{DockId, GroupAddr, PanelAddr};
        let addr = PanelAddr {
            group: GroupAddr { dock_id: DockId(0), group_idx: 0 },
            panel_idx: 0,
        };
        let mut st = state_with_colored_text();
        crate::panels::color_panel::dispatch("invert_active_color", addr, &mut st);
        let Element::Text(te) = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap() else {
            panic!("expected Text");
        };
        assert_eq!(te.fill, Some(Fill::new(Color::WHITE)), "black parent inverts to white");
        assert_eq!(te.tspans.len(), 2);
        assert_eq!(te.tspans[0].fill, None, "inheriting run stays inherit");
        assert_eq!(
            te.tspans[1].fill,
            Some(TspanFill::Paint(Fill::new(Color::rgb(0.0, 1.0, 1.0)))),
            "red run inverts to cyan"
        );

        // Complement on a multi-colour text whose parent is black (gray) and word is red:
        let mut st2 = state_with_colored_text();
        crate::panels::color_panel::dispatch("complement_active_color", addr, &mut st2);
        let Element::Text(te2) = st2.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap() else {
            panic!("expected Text");
        };
        assert_eq!(te2.fill, Some(Fill::new(Color::BLACK)), "black parent stays black");
        assert_eq!(
            te2.tspans[1].fill,
            Some(TspanFill::Paint(Fill::new(Color::rgb(0.0, 1.0, 1.0)))),
            "red word complements to cyan even when parent is gray"
        );
    }

    #[test]
    fn row623b_color_panel_over_selected_letters_and_caret_while_typing() {
        use crate::document::controller::FillSummary;
        use crate::geometry::tspan::TspanFill;
        use crate::tools::tool::ToolKind;

        let mut st = state_with_colored_text();
        // Open a text-edit session on the text element [0, 0] via TypeTool press.
        st.set_tool(ToolKind::Type);
        {
            let tab = st.tab_mut().unwrap();
            tab.model.zoom_level = 1.0;
            tab.model.view_offset_x = 0.0;
            tab.model.view_offset_y = 0.0;
            let tool = tab.tools.get_mut(&ToolKind::Type).unwrap();
            tool.on_press(&mut tab.model, 105.0, 105.0, false, false);
            tool.on_release(&mut tab.model, 105.0, 105.0, false, false);
            let session = tool.edit_session_mut().expect("TypeTool opened an edit session");
            // Select across the boundary ("lo wo" = 3..8) -> Mixed!
            session.set_insertion(3, false);
            session.set_insertion(8, true);
        }
        assert_eq!(st.active_fill_summary(), FillSummary::Mixed);

        // Select just "world" (6..11) -> Uniform(red)!
        {
            let tab = st.tab_mut().unwrap();
            let session = tab.tools.get_mut(&ToolKind::Type).unwrap().edit_session_mut().unwrap();
            session.anchor = 6;
            session.insertion = 11;
        }
        assert_eq!(
            st.active_fill_summary(),
            FillSummary::Uniform(Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))))
        );

        // Select "llo" (2..5) inside the black word and colour it blue via Color panel.
        {
            let tab = st.tab_mut().unwrap();
            let session = tab.tools.get_mut(&ToolKind::Type).unwrap().edit_session_mut().unwrap();
            session.anchor = 2;
            session.insertion = 5;
        }
        st.set_active_color(BLUE);
        assert_eq!(
            st.active_fill_summary(),
            FillSummary::Uniform(Some(Fill::new(BLUE)))
        );
        {
            let Element::Text(te) = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap() else {
                panic!("expected Text");
            };
            assert_eq!(te.fill, Some(Fill::new(Color::BLACK)), "parent fill unchanged");
            let runs: Vec<(&str, Option<TspanFill>)> =
                te.tspans.iter().map(|t| (t.content.as_str(), t.fill)).collect();
            assert_eq!(
                runs,
                vec![
                    ("He", None),
                    ("llo", Some(TspanFill::Paint(Fill::new(BLUE)))),
                    (" ", None),
                    ("world", Some(TspanFill::Paint(Fill::new(Color::rgb(1.0, 0.0, 0.0))))),
                ]
            );
        }

        // Setting the selected range to None via `/` (`set_active_color_none`) suppresses ONLY that range.
        crate::interpreter::renderer::dispatch_action("set_active_color_none", &serde_json::Map::new(), &mut st);
        assert_eq!(st.active_fill_summary(), FillSummary::Uniform(None));
        {
            let Element::Text(te) = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap() else {
                panic!("expected Text");
            };
            assert_eq!(te.tspans[1].fill, Some(TspanFill::None));
            assert_eq!(te.tspans[3].fill, Some(TspanFill::Paint(Fill::new(Color::rgb(1.0, 0.0, 0.0)))));
        }

        // Bare caret: setting a fill primes pending_override.fill without editing existing letters,
        // and typing consumes it into the new letters.
        {
            let tab = st.tab_mut().unwrap();
            let session = tab.tools.get_mut(&ToolKind::Type).unwrap().edit_session_mut().unwrap();
            session.set_insertion(0, false);
        }
        let green = Color::rgb(0.0, 1.0, 0.0);
        let before_doc = st.tab().unwrap().model.document().clone();
        st.set_active_color(green);
        assert_eq!(st.tab().unwrap().model.document().layers, before_doc.layers,
                   "bare caret colour pick must not rewrite existing text");
        assert_eq!(
            st.active_fill_summary(),
            FillSummary::Uniform(Some(Fill::new(green))),
            "Color panel reflects primed pending fill at bare caret"
        );
        {
            let tab = st.tab_mut().unwrap();
            let tool = tab.tools.get_mut(&ToolKind::Type).unwrap();
            tool.on_key_event(&mut tab.model, "X", crate::tools::tool::KeyMods::default());
        }
        {
            let Element::Text(te) = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap() else {
                panic!("expected Text");
            };
            assert_eq!(te.tspans[0].content, "X");
            assert_eq!(te.tspans[0].fill, Some(TspanFill::Paint(Fill::new(green))));
        }

        // Live drag (`set_active_color_live`) over selected range updates the range without pushing undo;
        // releasing commits ONE undo step, and ONE Undo restores the pre-drag colour (Row 623 LOW 3).
        {
            let mut drag_st = state_with_colored_text();
            drag_st.set_tool(ToolKind::Type);
            {
                let tab = drag_st.tab_mut().unwrap();
                tab.model.zoom_level = 1.0;
                tab.model.view_offset_x = 0.0;
                tab.model.view_offset_y = 0.0;
                let tool = tab.tools.get_mut(&ToolKind::Type).unwrap();
                tool.on_press(&mut tab.model, 105.0, 105.0, false, false);
                tool.on_release(&mut tab.model, 105.0, 105.0, false, false);
                let session = tool.edit_session_mut().unwrap();
                session.set_insertion(0, false);
                session.set_insertion(5, true);
            }
            assert!(!drag_st.tab().unwrap().model.can_undo(), "clean start has no undo");
            let yellow = Color::rgb(1.0, 1.0, 0.0);
            let cyan_live = Color::rgb(0.0, 1.0, 1.0);
            drag_st.set_active_color_live(yellow);
            assert_eq!(drag_st.active_fill_summary(), FillSummary::Uniform(Some(Fill::new(yellow))));
            assert!(!drag_st.tab().unwrap().model.can_undo(), "live drag tick 1 must push no undo");
            drag_st.set_active_color_live(cyan_live);
            assert_eq!(drag_st.active_fill_summary(), FillSummary::Uniform(Some(Fill::new(cyan_live))));
            assert!(!drag_st.tab().unwrap().model.can_undo(), "live drag tick 2 must push no undo");
            drag_st.set_active_color(cyan_live);
            assert!(drag_st.tab().unwrap().model.can_undo(), "release commits one undo step");
            drag_st.tab_mut().unwrap().model.undo();
            assert_eq!(
                drag_st.active_fill_summary(),
                FillSummary::Uniform(Some(Fill::new(Color::BLACK))),
                "one Undo restores pre-drag colour"
            );
            assert!(!drag_st.tab().unwrap().model.can_undo(), "entire drag+release was one undo step");
        }

        // Live drag (`set_active_color_live`) over selected range updates the range.
        {
            let tab = st.tab_mut().unwrap();
            let session = tab.tools.get_mut(&ToolKind::Type).unwrap().edit_session_mut().unwrap();
            session.set_insertion(0, false);
            session.set_insertion(1, true);
        }
        let cyan = Color::rgb(0.0, 1.0, 1.0);
        st.set_active_color_live(cyan);
        assert_eq!(st.active_fill_summary(), FillSummary::Uniform(Some(Fill::new(cyan))));

        // Color panel menu Invert over selected range acts ONLY on that range AND pushes recent colour (LOW 1).
        let addr = crate::workspace::workspace::PanelAddr {
            group: crate::workspace::workspace::GroupAddr {
                dock_id: crate::workspace::workspace::DockId(0),
                group_idx: 0,
            },
            panel_idx: 0,
        };
        crate::panels::color_panel::dispatch("invert_active_color", addr, &mut st);
        assert_eq!(
            st.active_fill_summary(),
            FillSummary::Uniform(Some(Fill::new(Color::rgb(1.0, 0.0, 0.0)))),
            "cyan inverts to red on the selected letter alone"
        );
        assert_eq!(
            st.tab().unwrap().model.recent_colors.first().map(|s| s.as_str()),
            Some("#ff0000"),
            "inverting selected letters must push the inverted colour to recent_colors"
        );

        // With fill_on_top == false, stroke writes still act on the element's stroke (not tspan fill).
        st.fill_on_top = false;
        st.set_active_color(BLUE);
        {
            let Element::Text(te) = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap() else {
                panic!("expected Text");
            };
            assert_eq!(te.stroke.as_ref().map(|s| s.color), Some(BLUE));
            assert_eq!(
                te.tspans[0].fill,
                Some(TspanFill::Paint(Fill::new(Color::rgb(1.0, 0.0, 0.0)))),
                "stroke write must leave tspan fill untouched"
            );
        }
    }

    #[test]
    fn row623_caret_fill_and_bold_survive_both_orders() {
        use crate::geometry::tspan::TspanFill;
        use crate::tools::tool::ToolKind;

        for color_first in [true, false] {
            let mut st = state_with_colored_text();
            st.set_tool(ToolKind::Type);
            {
                let tab = st.tab_mut().unwrap();
                tab.model.zoom_level = 1.0;
                tab.model.view_offset_x = 0.0;
                tab.model.view_offset_y = 0.0;
                let tool = tab.tools.get_mut(&ToolKind::Type).unwrap();
                tool.on_press(&mut tab.model, 105.0, 105.0, false, false);
                tool.on_release(&mut tab.model, 105.0, 105.0, false, false);
                let session = tool.edit_session_mut().unwrap();
                session.set_insertion(0, false);
            }
            if color_first {
                st.set_active_color(BLUE);
                st.character_panel.style_name = "Bold".into();
                st.apply_character_panel_to_selection("style_name");
            } else {
                st.character_panel.style_name = "Bold".into();
                st.apply_character_panel_to_selection("style_name");
                st.set_active_color(BLUE);
            }
            {
                let tab = st.tab_mut().unwrap();
                let tool = tab.tools.get_mut(&ToolKind::Type).unwrap();
                tool.on_key_event(&mut tab.model, "Z", crate::tools::tool::KeyMods::default());
            }
            let Element::Text(te) = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap() else {
                panic!("expected Text");
            };
            assert_eq!(te.tspans[0].content, "Z", "color_first={color_first}");
            assert_eq!(
                te.tspans[0].fill,
                Some(TspanFill::Paint(Fill::new(BLUE))),
                "typed letter must keep pending blue fill (color_first={color_first})"
            );
            assert_eq!(
                te.tspans[0].font_weight.as_deref(),
                Some("bold"),
                "typed letter must keep pending bold weight (color_first={color_first})"
            );
        }
    }

    #[test]
    fn row623_range_fill_summary_skips_empty_tspans() {
        use crate::document::controller::{element_range_fill_summary, FillSummary};
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 256 128"><g><text fill="rgb(0,0,0)" stroke="none" font-family="sans-serif" font-size="16" x="0" y="20" xml:space="preserve"><tspan jas:role="paragraph"></tspan><tspan fill="rgb(0,0,255)">First</tspan><tspan jas:role="paragraph"></tspan><tspan fill="rgb(0,0,255)">Second</tspan></text></g></svg>"#;
        let doc = crate::geometry::svg::svg_to_document(svg);
        let elem = doc.get_element(&vec![0, 0]).expect("text");
        assert_eq!(
            element_range_fill_summary(elem, 0, 11),
            FillSummary::Uniform(Some(Fill::new(BLUE))),
            "empty paragraph tspan between two blue runs must not make range summary Mixed"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn row713_set_appearance_shows_appearance() {
        let mut st = AppState::new();
        let _ = take_shown_appearances();
        st.set_appearance("light_gray");
        assert_eq!(
            take_shown_appearances(),
            vec!["light_gray".to_string()],
            "set_appearance must call show_appearance"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn row713_switch_layout_shows_appearance() {
        let mut st = AppState::new();
        st.save_layout_as("Row713Saved");
        // Another appearance than the layout's, so that showing the one that
        // is left (the call before the load) is not taken for the right one.
        st.set_appearance("light_gray");
        let _ = take_shown_appearances();
        st.switch_layout("Row713Saved");
        assert_eq!(
            take_shown_appearances(),
            vec!["dark_gray".to_string()],
            "switch_layout must show the appearance of the layout it loads"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn row713_revert_to_saved_shows_appearance() {
        let mut st = AppState::new();
        st.save_layout_as("Row713Saved");
        st.set_appearance("medium_gray");
        let _ = take_shown_appearances();
        st.revert_to_saved();
        assert_eq!(
            take_shown_appearances(),
            vec!["dark_gray".to_string()],
            "revert_to_saved must show the appearance of the saved layout"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn row713_reset_to_default_shows_appearance() {
        let mut st = AppState::new();
        st.set_appearance("light_gray");
        let _ = take_shown_appearances();
        st.reset_to_default();
        assert_eq!(
            take_shown_appearances(),
            vec!["dark_gray".to_string()],
            "reset_to_default must call show_appearance"
        );
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
thread_local! {
    static SHOWN_APPEARANCES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn take_shown_appearances() -> Vec<String> {
    SHOWN_APPEARANCES.with(|log| std::mem::take(&mut *log.borrow_mut()))
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_appearance_tests {
    use super::AppState;
    use crate::workspace::app::appearance_bootstrap_js;
    use crate::workspace::workspace::{AppConfig, WorkspaceLayout, WORKSPACE_LAYOUT_NAME};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    fn active_appearance() -> String {
        js_sys::eval("getActiveAppearance()")
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_default()
    }

    fn root_pane_bg() -> String {
        js_sys::eval("document.documentElement.style.getPropertyValue('--jas-pane-bg').trim()")
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_default()
    }

    /// Row 713: taking off `self.show_appearance()` from `set_appearance`,
    /// `switch_layout`, `revert_to_saved`, or `reset_to_default` leaves the
    /// page's active appearance and `--jas-pane-bg` stuck on the old theme.
    #[wasm_bindgen_test]
    fn row713_web_appearance_updates_on_set_switch_revert_and_reset() {
        let storage = web_sys::window().and_then(|w| w.local_storage().ok()?);
        let saved_name = "Row713Saved";
        let ws_key = WorkspaceLayout::storage_key_for(WORKSPACE_LAYOUT_NAME);
        let saved_key = WorkspaceLayout::storage_key_for(saved_name);

        let _ = js_sys::eval("delete window.activeAppearanceName;");
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let _ = js_sys::eval(&appearance_bootstrap_js(&ws));

        let mut st = AppState::new();
        st.set_appearance("light_gray");
        assert_eq!(active_appearance(), "light_gray", "set_appearance updates page");
        assert_eq!(root_pane_bg(), "#f0f0f0", "set_appearance updates --jas-pane-bg");

        st.save_layout_as(saved_name);
        st.set_appearance("medium_gray");
        assert_eq!(active_appearance(), "medium_gray");
        assert_eq!(root_pane_bg(), "#565656");

        st.revert_to_saved();
        assert_eq!(active_appearance(), "light_gray", "revert_to_saved must call show_appearance");
        assert_eq!(root_pane_bg(), "#f0f0f0", "revert_to_saved must update --jas-pane-bg");

        st.reset_to_default();
        assert_eq!(active_appearance(), "dark_gray", "reset_to_default must call show_appearance");
        assert_eq!(root_pane_bg(), "#3c3c3c", "reset_to_default must update --jas-pane-bg");

        st.switch_layout(saved_name);
        assert_eq!(active_appearance(), "light_gray", "switch_layout must call show_appearance");
        assert_eq!(root_pane_bg(), "#f0f0f0", "switch_layout must update --jas-pane-bg");

        if let Some(s) = storage {
            let _ = s.remove_item(&ws_key);
            let _ = s.remove_item(&saved_key);
            let _ = s.remove_item(AppConfig::STORAGE_KEY);
        }
        let _ = js_sys::eval("applyAppearance('dark_gray')");
    }
}

/// Row 787: the paint in hand is the app's, and the document in front holds it
/// (`stroke_apply/paint_in_hand.json`; COLOR.md, "Where the DEFAULT colours
/// live"). The engine asks the same file in `ffi.rs`, the Mac in
/// `PaintInHandCorpusTests.swift`.
#[cfg(test)]
mod paint_in_hand {
    use super::*;
    use crate::interpreter::renderer::dispatch_action;
    use crate::workspace::dock_panel::{build_live_panel_overrides, build_live_state_map};
    use crate::document::document::Document;
    use serde_json::Value;

    fn front(st: &mut AppState, name: &Value) -> usize {
        let name = name.as_str().unwrap();
        st.tabs.iter().position(|t| t.model.filename == name).unwrap_or_else(|| panic!("no document {name}"))
    }

    fn draw(st: &mut AppState) {
        let tab = st.tab_mut().unwrap();
        let tool = tab.tools.get_mut(&ToolKind::Rect).unwrap();
        tool.on_press(&mut tab.model, 300.0, 300.0, false, false);
        tool.on_move(&mut tab.model, 350.0, 340.0, false, false, true);
        tool.on_release(&mut tab.model, 350.0, 340.0, false, false);
    }

    /// What the panels show apart from `want`, a document open or none.
    fn looks(st: &AppState, name: &str, want: &Value) -> Vec<String> {
        let (state, panel) = (build_live_state_map(st), build_live_panel_overrides(st));
        let mut bad = Vec::new();
        for (key, want) in [("fill_color", &want["fill"]), ("stroke_color", &want["stroke"])] {
            if state[key] != *want { bad.push(format!("{name}: {key} shows {}, not {want}", state[key])); }
        }
        if let Some(w) = want["width"].as_f64() && panel["weight"].as_f64() != Some(w) {
            bad.push(format!("{name}: the panel shows a weight of {}, not {w}", panel["weight"]));
        }
        bad
    }

    #[test]
    fn the_document_in_front_holds_the_paint_in_hand() {
        let corpus: Value = serde_json::from_str(include_str!(
            "../../../test_fixtures/stroke_apply/paint_in_hand.json")).unwrap();
        let svg = corpus["svg"].as_str().unwrap();
        let (mut bad, mut asked, mut shown) = (Vec::new(), 0, 0);
        for case in corpus["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let mut st = AppState::new();
            st.tabs.clear();
            st.active_tab = 0;
            for step in case["steps"].as_array().unwrap() {
                let (what, arg) = step.as_object().unwrap().iter().find(|(k, _)| *k != "params").unwrap();
                match what.as_str() {
                    "new" => {
                        st.add_tab(TabState::new());
                        st.tab_mut().unwrap().model.filename = arg.as_str().unwrap().into();
                    }
                    "open" => crate::workspace::test_hook::open(&mut st, svg, arg.as_str().unwrap()),
                    "front" => { let i = front(&mut st, arg); st.show_tab(i); }
                    "close" => {
                        let i = front(&mut st, arg);
                        let model = &mut st.tabs[i].model;
                        model.mark_saved();
                        assert!(crate::interpreter::renderer::request_close_tab(&mut st, i).is_empty(), "{name}: it asked to save");
                    }
                    "show" => { bad.extend(looks(&st, name, arg)); shown += 1; }
                    "do" => {
                        let params = step.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
                        dispatch_action(arg.as_str().unwrap(), &params, &mut st);
                    }
                    "commit" => st.commit_stroke_field(arg[0].as_str().unwrap(), &arg[1]),
                    "draw" => {
                        if st.tab().unwrap().model.document().selection.is_empty() {
                            bad.extend(looks(&st, name, arg));
                            shown += 1;
                        }
                        let before = st.tab().unwrap().model.document().layers[0].children().unwrap().len();
                        draw(&mut st);
                        let layer = st.tab().unwrap().model.document().layers[0].clone();
                        let children = layer.children().unwrap();
                        assert_eq!(children.len(), before + 1, "{name}: one shape is drawn");
                        let got = crate::interpreter::stroke_host::paint_drawn(children.last().unwrap(), arg);
                        if got != *arg { bad.push(format!("{name}: it draws {got}, not {arg}")); }
                        asked += 1;
                    }
                    _ => panic!("{name}: no step {what}"),
                }
            }
        }
        assert!(asked >= 22 && shown >= 28, "{asked} shapes drawn, {shown} times beside the panels");
        assert!(bad.is_empty(), "{} apart:\n{}", bad.len(), bad.join("\n"));
    }

    /// The app with no document open.
    fn empty_app() -> AppState {
        let mut st = AppState::new();
        st.tabs.clear();
        st.active_tab = 0;
        st
    }

    /// `set_active_color_none` clears both tiers so the next document takes it.
    #[test]
    fn a_none_is_in_hand_in_the_next_document() {
        for fill_side in [true, false] {
            let mut st = empty_app();
            st.add_tab(TabState::new());
            st.fill_on_top = fill_side;
            crate::interpreter::renderer::dispatch_action("set_active_color_none", &serde_json::Map::new(), &mut st);
            st.add_tab(TabState::new());
            let next = &st.tab().unwrap().model;
            assert_eq!((next.default_fill.is_none(), next.default_stroke.is_none()), (fill_side, !fill_side));
        }
    }

    /// The x of an edited document behind brings it to the front to ask; it
    /// stays there when the person keeps it, so it holds the paint in hand.
    #[test]
    fn a_document_that_asks_to_save_holds_it_too() {
        let mut st = empty_app();
        st.add_tab(TabState::new());
        draw(&mut st);
        st.add_tab(TabState::new());
        st.set_active_color(Color::from_hex("ff0000").unwrap());
        assert!(!crate::interpreter::renderer::request_close_tab(&mut st, 0).is_empty(), "fixture: it asks");
        assert_eq!(st.active_tab, 0);
        assert_eq!(st.tab().unwrap().model.default_fill.map(|f| f.color.to_hex()).as_deref(), Some("ff0000"));
    }

    /// The documents of the last session: the one in front holds the app's
    /// paint, and a place past the last is the last.
    #[test]
    fn a_restored_document_in_front_holds_it() {
        let two = || vec![("a".to_string(), Document::default()), ("b".to_string(), Document::default())];
        for (saved, front) in [(0, 0), (1, 1), (7, 1)] {
            let st = AppState::with_session(Some((saved, two())));
            assert_eq!((st.active_tab, st.tabs.len()), (front, 2));
            let model = &st.tab().unwrap().model;
            assert!(st.app_default_fill.is_some() && st.app_default_stroke.is_some());
            assert_eq!((model.default_fill, model.default_stroke), (st.app_default_fill, st.app_default_stroke), "saved in front: {saved}");
        }
    }
}
