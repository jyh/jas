//! # The `web` gate lives HERE, not on the module as a whole
//!
//! Until 2026-07-30 `lib.rs` read `#[cfg(feature = "web")] pub mod workspace;`,
//! which put the ENTIRE workspace layer — layout types, the layout-op
//! dispatcher, pane geometry, key-chord resolution, the menu structure, the
//! theme, and the cross-language fixture serializer — out of reach of a
//! `--no-default-features` build. **Nine of these seventeen submodules import
//! nothing from Dioxus, `web_sys`, or the app shell.** They are pure data and
//! pure functions, and they were unbuildable and untestable on a native target
//! for no reason other than the address they live at.
//!
//! Measured: moving the gate inward took the native lib test target from
//! **1839 tests to 2024** — 185 tests that could always have run natively and
//! never did.
//!
//! That matters beyond tidiness. `resolve_key` and `layout_apply` are pinned
//! CROSS-LANGUAGE by the key and workspace-operation corpora, and D1 put a
//! sixth port on this same Rust core. A shared law whose tests only run in one
//! build is a law with one witness, and this repo has already paid for that
//! shape once: the text-width law lived in web-gated `tools` while being the
//! only definition, so the native arm reimplemented it wrongly twice over and
//! nothing could see the divergence (CHARWIDTH, `text_measure.rs`). Same
//! disease, larger organ.
//!
//! **The rule for this file:** a submodule is gated only if it genuinely needs
//! the frontend — Dioxus components, `web_sys`, or `AppState`/`TabState`. Each
//! gate below says which. If you add a submodule, do not gate it by reflex;
//! gate it because the compiler says you must.

// Dioxus component tree for the whole app.
#[cfg(feature = "web")]
// Most lib-only Dioxus host code: callbacks, view helpers, and
// scaffolding wired indirectly through Dioxus signals don't trip the
// reachability analyzer.
#[allow(dead_code)]
pub mod app;
// The app shell: AppState/TabState and the live signal graph.
#[cfg(feature = "web")]
pub(crate) mod app_state;
// Reads and writes the browser clipboard through web_sys.
#[cfg(feature = "web")]
pub(crate) mod clipboard;
// Pure ColorMode enum (the Color panel view itself is YAML-driven). NOT gated.
pub mod color_panel_view;
// color_picker.rs and color_picker_dialog.rs removed — uses YAML dialog system
#[cfg(feature = "web")]
pub(crate) mod dock_panel;
// The field over an artboard's name: a Dioxus view over AppState.
#[cfg(feature = "web")]
pub(crate) mod name_field;
// Keyboard event plumbing bound to web_sys KeyboardEvent.
#[cfg(feature = "web")]
pub(crate) mod keyboard;
// The level-2 test hook (`window.__jasTest`, installed only under `?jas_test=1`).
// Gated: its commands operate on AppState/TabState.
#[cfg(feature = "web")]
pub(crate) mod test_hook;
// The single runtime LAYOUT-op dispatcher (OP_LOG.md §12, Fork 5, Increment
// 3d-2): production layout mutations and the cross-language harness share this
// one per-verb body. Promoted from the web-gated harness `apply_workspace_op`.
// NOT gated: it is the shared body a cross-language corpus pins.
pub mod layout_apply;
pub(crate) mod local_fonts;
// Where the Left and Bottom anchored docks are drawn (WORKSPACE.md
// §"Anchored Docks by Edge"). NOT gated: it is arithmetic over the layout.
pub mod edge_dock;
// NOT gated: the menu STRUCTURE is data; only its rendering is a view.
pub mod menu;
// NOT gated: the menu's model-pure verbs, shared by every route.
pub mod menu_native;
#[cfg(feature = "web")]
pub mod menu_bar;
// Pane layout API surface includes accessors used externally and a
// few helpers reserved for the cross-app propagation
// (project_pane_propagation memory).
// NOT gated: pane geometry is arithmetic.
#[allow(dead_code)]
pub mod pane;
// Pure key-chord → action resolution (TESTING_STRATEGY.md §5 rec 3),
// pinned cross-language by the key corpus. NOT gated — a corpus-pinned law
// must be measurable in every build that carries it.
pub mod resolve_key;
// save_dialog.rs removed — workspace save-as uses YAML dialog system
// What an app keeps between two starts: the page's storage, or a folder. Not
// gated: the web and the Windows app run it, and a build with neither keeps
// nothing and uses a part of it.
#[allow(dead_code)]
pub(crate) mod kept;
#[allow(dead_code)]
pub(crate) mod session;
// Not gated: what it takes from the app shell is gated inside.
#[allow(dead_code)]
pub(crate) mod screen_color;
// Cross-language fixture serialization; consumed only by tests and
// the workspace_roundtrip binary, not the main lib. NOT gated: it is the
// serializer the conformance corpus compares through.
#[allow(dead_code)]
pub mod test_json;
// Gated, and this one was decided rather than assumed: `theme` carries no tests
// at all, and every one of its consumers is itself a web-gated view
// (app, app_state, dock_panel, menu_bar, dialog_view, panel_menu_view). It
// emits CSS strings and baked SVG. Leaving it native bought 24 dead-code
// warnings and not one measurable line.
#[cfg(feature = "web")]
pub mod theme;
// Workspace layout types expose a wide JSON-shape API; many fields
// are used only by tests and external tooling. NOT gated: WorkspaceLayout and
// its pane tree are data.
#[allow(dead_code)]
pub mod workspace;
