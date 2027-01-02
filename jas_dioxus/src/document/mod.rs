pub mod artboard;
pub mod artboard_artwork;
pub mod boolean_ops;
pub mod box_tool;
pub mod controller;
pub mod dependency_index;
pub mod document;
pub mod document_setup;
pub mod evaluated_bounds;
pub mod selection_geometry;
pub mod together;
pub mod id_index;
pub mod keep_place;
pub mod layers_drop;
pub mod model;
pub mod op_apply;
// The NATIVE document walk (row CV): install this document's paint context,
// then emit every layer through the Painter seam. Declared here so both the
// library and the app binary see it (`main.rs` re-declares only the TOP-LEVEL
// module tree, and `document` is already in it).
pub mod paint;
pub mod op_log;
pub mod print_preferences;
pub mod snap;
pub mod view_glide;

// Container-seeded equivalence for the panel-ctx layer. See the module
// header: this is the layer panel_bind_values structurally cannot reach.
// `#[cfg(test)]`: the module is nothing but a seeder and its relation, so in a
// lib build its `wrap_at` is dead code and said so in two warnings.
#[cfg(test)]
pub mod selection_summary_seed_tests;
#[cfg(test)]
pub(crate) mod test_fixture;
