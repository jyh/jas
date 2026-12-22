//! THE RECORDED CORPUS, EMBEDDED — so a backend that cannot touch a filesystem
//! can still be driven by the SAME ARTIFACT as one that can.
//!
//! `direct2d/replay.rs` reads `testdata/*.json` with `read_dir`. A wasm backend
//! has no filesystem, so without this the Canvas2D lane could only ever be
//! driven by the scene BUILDERS — which is a different object. The builders are
//! the producer; these files are the artifact both backends must agree on, and
//! "display-list equivalence" is a claim about the artifact.
//!
//! ⛔ AN EMBEDDED LIST GOES STALE SILENTLY. Adding a scene to `testdata/` and
//! forgetting this file would shrink the wasm lane's corpus while every test
//! still passed — the coverage would drop and nothing would say so. That is why
//! [`tests::embedded_corpus_matches_the_directory`] exists and runs natively,
//! where the directory IS readable: it is the only thing standing between this
//! list and quiet rot.

/// `(file name, contents)` for every recorded scene, sorted by name.
pub const SCENES: &[(&str, &str)] = &[
    ("a6_alpha_law.json", include_str!("testdata/a6_alpha_law.json")),
    ("a6_blend.json", include_str!("testdata/a6_blend.json")),
    ("a6_law_variants.json", include_str!("testdata/a6_law_variants.json")),
    ("a6_layer_no_mask.json", include_str!("testdata/a6_layer_no_mask.json")),
    ("a6_nested_layers.json", include_str!("testdata/a6_nested_layers.json")),
    // A7 (2026-11-21): the page knockout walk of the design block's §5 scene,
    // recorded from `document::paint::emit_document` -- the only scene that
    // drives `Capability::KnockoutLayers`.
    ("a7_knockout.json", include_str!("testdata/a7_knockout.json")),
    ("group_blend.json", include_str!("testdata/group_blend.json")),
    ("ref_circle_convert.json", include_str!("testdata/ref_circle_convert.json")),
    ("ref_ellipse_convert.json", include_str!("testdata/ref_ellipse_convert.json")),
    ("ref_gradients.json", include_str!("testdata/ref_gradients.json")),
    ("ref_groups.json", include_str!("testdata/ref_groups.json")),
    ("ref_line_convert.json", include_str!("testdata/ref_line_convert.json")),
    // ROW CV -- live geometry as the walk emits it. This one earns its place in
    // the BROWSER lane in particular: replaying it drives the evaluated rings
    // through the real Canvas2D backend, which is the only place the native
    // lowering and the shipped renderer meet on the same artifact.
    ("ref_live.json", include_str!("testdata/ref_live.json")),
    ("ref_path_convert.json", include_str!("testdata/ref_path_convert.json")),
    ("ref_paths.json", include_str!("testdata/ref_paths.json")),
    ("ref_polygon_convert.json", include_str!("testdata/ref_polygon_convert.json")),
    ("ref_polyline_convert.json", include_str!("testdata/ref_polyline_convert.json")),
    ("ref_rect_convert.json", include_str!("testdata/ref_rect_convert.json")),
    ("ref_rect_gradstroke_convert.json", include_str!("testdata/ref_rect_gradstroke_convert.json")),
    ("ref_shapes.json", include_str!("testdata/ref_shapes.json")),
    ("ref_stroke_styles.json", include_str!("testdata/ref_stroke_styles.json")),
    ("scene_golden.json", include_str!("testdata/scene_golden.json")),
];

/// How many pixels of two pictures differ, each a picture `width` wide of pixels
/// of `n` numbers: a pixel of one that is neither the colour the other has there nor
/// one between the colours around it. A reader moves the edge of a line or a letter
/// to the pixels in its own way, so an edge may be half a pixel off.
#[cfg(test)]
pub(crate) fn apart(width: usize, n: usize, a: &[u8], b: &[u8]) -> usize {
    strays(width, n, a, b).len() + strays(width, n, b, a).len()
}

/// The pixels of `a`, by their places, that no pixel of `b` in reach accounts for (`apart`).
#[cfg(test)]
pub(crate) fn strays(width: usize, n: usize, a: &[u8], b: &[u8]) -> Vec<usize> {
    let height = a.len() / n / width;
    (0..width * height).filter(|&i| {
        let (x, y) = (i % width, i / width);
        (0..n).any(|c| a[i * n + c].abs_diff(b[i * n + c]) > 8 && {
            let around = (y.saturating_sub(1)..(y + 2).min(height)).flat_map(|v| (x.saturating_sub(1)..(x + 2).min(width)).map(move |u| b[(v * width + u) * n + c]));
            let (low, high) = around.fold((255, 0), |(l, h), v: u8| (l.min(v), h.max(v)));
            a[i * n + c] < low.saturating_sub(8) || a[i * n + c] > high.saturating_add(8)
        })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::SCENES;

    /// ⛔ THE ANTI-DRIFT ARM. Runs natively, where `testdata/` can be listed.
    #[test]
    fn embedded_corpus_matches_the_directory() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/painter/testdata");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .expect("testdata must be readable")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".json"))
            .collect();
        on_disk.sort();
        let embedded: Vec<String> = SCENES.iter().map(|(n, _)| n.to_string()).collect();
        assert_eq!(embedded, on_disk,
                   "the embedded corpus and testdata/ have diverged -- a scene \
                    added to one and not the other silently changes what the \
                    wasm lane replays");
        // ...and it must not be empty, or the check above passes on two voids.
        assert!(!on_disk.is_empty(), "the corpus is empty; nothing is being replayed");
    }

    /// Every embedded scene must parse as an array of command objects. A file
    /// that is present but unparseable would otherwise surface as a zero-op
    /// replay, which reads as "nothing to do" rather than as a broken fixture.
    #[test]
    fn every_embedded_scene_parses_as_a_command_array() {
        for (name, text) in SCENES {
            let v: serde_json::Value = serde_json::from_str(text)
                .unwrap_or_else(|e| panic!("{name} is not valid JSON: {e}"));
            let a = v.as_array().unwrap_or_else(|| panic!("{name} is not an array"));
            assert!(!a.is_empty(), "{name} holds no commands");
            for op in a {
                assert!(op.get("cmd").and_then(serde_json::Value::as_str).is_some(),
                        "{name} has a record with no `cmd`");
            }
        }
    }
}
