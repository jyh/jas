pub mod align;
pub mod arrangement;
pub mod arrow_trim;
pub mod arrowheads;
pub mod gradient_handles;
pub mod gradient_remap;
pub mod gradient_spread;
pub mod boolean;
pub mod conform;
pub mod calligraphic_outline;
pub mod art_along_path;
pub mod pattern_along_path;
pub mod bristle_stroke;
pub mod brush_json;
pub mod dash_renderer;
pub mod fit_curve;
pub mod simplify;
pub mod stroke_area;
pub mod hit_test;
pub mod boolean_normalize;
pub mod outline;
pub mod outline_boolean;
pub mod line_cut;
pub mod outline_tidy;
pub mod planar;
pub mod path_text_layout;
// Pencil shape recognition; consumed by the algorithm_roundtrip
// cross-language test binary, not the main app lib.
#[allow(dead_code)]
pub mod shape_recognize;
pub mod corpus_text_measure;
// Region metrics for the boolean conformance harness. Every item is
// test/harness-only by design — the app never measures a PolygonSet — so
// the allow is module-wide rather than per item.
#[allow(dead_code)]
pub mod polygon_metrics;
pub mod text_layout;
pub mod text_layout_paragraph;
pub mod text_runs;
// NOT gated: only the three DRAWING functions inside need a canvas context,
// and they carry the gate themselves. The width profile, the offset rails and
// the caps are arithmetic that both active ports must agree on -- the
// `offset_path` algorithm family drives them, and all six of the module's own
// tests exercise the same arithmetic without touching a canvas.
pub mod offset_path;
pub mod hyphenator;
pub mod knuth_plass;
pub mod layers_filter;
pub mod magic_wand;
pub mod eyedropper;
pub mod tip_sweep;
pub mod transform_apply;
