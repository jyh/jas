//! Cross-language equivalence tests.
//!
//! These tests read shared fixtures from `test_fixtures/` at the
//! repository root.  All four language implementations run the same
//! fixtures, so passing here means the Rust implementation agrees with
//! the canonical expected values.

#[cfg(test)]
pub(crate) mod tests {
    use crate::algorithms::hit_test;
    use crate::document::model::Model;
    use crate::geometry::binary::{document_to_binary, binary_to_document};
    use crate::geometry::svg::{document_to_svg, svg_to_document};
    use crate::geometry::test_json::{document_to_test_json, test_json_to_document};

    /// Path to the shared test fixtures directory, relative to the Rust
    /// crate root (`jas_dioxus/`).
    const FIXTURES: &str = "../test_fixtures";

    /// Read a fixture file and return its contents.
    fn read_fixture(path: &str) -> String {
        let full = format!("{}/{}", FIXTURES, path);
        std::fs::read_to_string(&full)
            .unwrap_or_else(|e| panic!("Failed to read fixture {}: {}", full, e))
    }

    /// Run a single SVG parse-equivalence test:
    /// 1. Read the SVG file.
    /// 2. Parse it into a Document.
    /// 3. Serialize to canonical test JSON.
    /// 4. Compare against the expected JSON file.
    fn assert_svg_parse(name: &str) {
        let svg = read_fixture(&format!("svg/{}.svg", name));
        let expected = read_fixture(&format!("expected/{}.json", name));
        let expected = expected.trim();

        let doc = svg_to_document(&svg);
        let actual = document_to_test_json(&doc);

        if actual != expected {
            // Show a useful diff on failure.
            eprintln!("=== EXPECTED ({}) ===", name);
            eprintln!("{}", expected);
            eprintln!("=== ACTUAL ({}) ===", name);
            eprintln!("{}", actual);
            panic!(
                "Cross-language test '{}' failed: canonical JSON mismatch",
                name
            );
        }
    }

    // ---------------------------------------------------------------
    // SVG round-trip idempotence: parse → serialize → parse
    // should produce the same canonical JSON.
    // ---------------------------------------------------------------

    fn assert_svg_roundtrip(name: &str) {
        let svg = read_fixture(&format!("svg/{}.svg", name));
        let doc1 = svg_to_document(&svg);
        let json1 = document_to_test_json(&doc1);

        let svg2 = document_to_svg(&doc1);
        let doc2 = svg_to_document(&svg2);
        let json2 = document_to_test_json(&doc2);

        if json1 != json2 {
            eprintln!("=== FIRST PARSE ({}) ===", name);
            eprintln!("{}", json1);
            eprintln!("=== AFTER ROUND-TRIP ({}) ===", name);
            eprintln!("{}", json2);
            panic!("SVG round-trip '{}' failed: canonical JSON changed after serialize→parse", name);
        }
    }

    // ---------------------------------------------------------------
    // Canonical JSON round-trip: parse JSON → Document → JSON
    // ---------------------------------------------------------------

    #[test]
    fn json_roundtrip_all_expected() {
        let names = [
            "line_basic", "rect_basic", "rect_with_stroke",
            "circle_basic", "ellipse_basic",
            "polyline_basic", "polygon_basic", "path_all_commands",
            "text_basic", "text_path_basic",
            // Tspan-bearing text fixtures (TSPAN.md): styled runs + xml:space
            // content round-trip through test_json. Mirrors the Swift
            // jsonRoundtripAllExpected registration.
            "text_with_tspans", "text_tspan_character_attrs", "text_path_with_tspans", "text_xml_space_preserve",
            "group_nested", "transform_translate", "transform_rotate",
            "multi_layer", "complex_document",
            // Stable identity: elements carrying an `id` must survive the
            // test_json parse->serialize round-trip identically in all apps.
            "element_ids",
            // Live elements: reference + compound round-trip through test_json
            // (REFERENCE_GRAPH.md Phase 1a). Compound now carries `operation`.
            "live_reference_roundtrip", "live_compound_roundtrip",
            // A compound shape carrying its own stable id.
            "live_compound_id",
            // Row 564: how an element blends, what is hidden, which side a
            // stroke is on, a live copy's own paint, concepts and recipes, and
            // what an artboard says of itself.
            "kept_looks", "kept_live",
            // Row 512: files written before and after the compound schema mark.
            "compound_old_files", "compound_own_transform",
            // Symbols P1: the `symbols` array (a master) + the instance in
            // layers round-trips through test_json (SYMBOLS.md §10).
            "symbols_basic",
            // Symbols P4: a reference whose instance `transform` field is set
            // (the `instance_transform` key) round-trips through test_json
            // distinct from common.transform (SYMBOLS.md §4 / Fork F2).
            "reference_instance_transform",
            // CONCEPTS.md 3b: a Generated concept-instance (concept id +
            // params). JasSwift's jsonRoundtripAllExpected called this "the
            // cross-language pin for the generated kind" while Rust's list
            // did not carry it at all — a ONE-SIDED pin wearing a
            // cross-language label. Registered here so the claim is true.
            "generated_polygon",
            // ANY ELEMENT CARRIES A NAME, live kinds included (the name maps
            // to SVG inkscape:label). live_named names the compound AND the
            // reference AND both operands; live_named_recipe names the
            // recorded and the generated kinds, which had no SVG read path
            // until 2026-12-18 (kept_live.svg holds both now).
            "live_named", "live_named_recipe",
            // LOCKSVG: the two lock goldens pin the canonical-JSON lane too,
            // so a `locked` regression in test_json cannot hide behind the SVG
            // lane being the one under repair.
            "locked_layer_and_element", "locked_all_kinds",
            // A Line's width profile (`jas:width-points`) across the SVG
            // boundary; the three readers parse the same bytes.
            "line_width_profile",
            // STATUS-jas row 53(b): a layer's optional colour (`jas:layer-color`).
            "layer_color",
            "layers_hidden_and_not_for_print",
        ];
        for name in &names {
            let json1 = read_fixture(&format!("expected/{}.json", name));
            let json1 = json1.trim();
            let doc = test_json_to_document(json1);
            let json2 = document_to_test_json(&doc);
            assert_eq!(json1, json2,
                "JSON round-trip '{}' failed: parse→serialize changed the canonical JSON", name);
        }
    }

    // ---------------------------------------------------------------
    // Binary round-trip: JSON → Document → binary → Document → JSON
    // ---------------------------------------------------------------

    #[test]
    fn binary_roundtrip_all_expected() {
        let names = [
            "line_basic", "rect_basic", "rect_with_stroke",
            "circle_basic", "ellipse_basic",
            "polyline_basic", "polygon_basic", "path_all_commands",
            "text_basic", "text_path_basic",
            // Tspan-bearing text fixtures (TSPAN.md): styled runs + xml:space
            // content round-trip through the binary codec (self-roundtrip
            // only; no Python-generated .bin exists for these). Mirrors the
            // Swift binaryRoundtripAllExpected registration.
            "text_with_tspans", "text_tspan_character_attrs", "text_path_with_tspans", "text_xml_space_preserve",
            "group_nested", "transform_translate", "transform_rotate",
            "multi_layer", "complex_document",
            // Stable identity (binary v2): id+name round-trip generically.
            "element_ids",
            // Live elements round-trip through binary (Phase 2b): reference +
            // compound (TAG_LIVE, kind-discriminated).
            "live_reference_roundtrip", "live_compound_roundtrip",
            // A compound shape carrying its own stable id.
            "live_compound_id",
            // Row 512: files written before and after the compound schema mark.
            "compound_old_files", "compound_own_transform",
            // Symbols P1: the master store rides the trailing element array in
            // the binary document (SYMBOLS.md §5); JSON-compare round-trip.
            "symbols_basic",
            // Symbols P4: the instance transform packs at TAG_LIVE slot 9 and
            // round-trips through binary distinct from common.transform
            // (SYMBOLS.md §4 / Fork F2).
            "reference_instance_transform",
            // A live element's `name` rides the generic common block at
            // TAG_LIVE slot 5 like every other element's. Both fixtures name
            // their live elements, so a codec that packed nil there reds.
            "live_named", "live_named_recipe",
            // Row 564, and 565: `kept_looks` has artboards and their options.
            "kept_looks", "kept_live",
            // LOCKSVG: `common.locked` rides pack_common slot 1 and always
            // did; these two goldens make that a MEASUREMENT rather than an
            // assumption, on a document where the flag is actually true.
            "locked_layer_and_element", "locked_all_kinds",
            // A Line's width profile (`jas:width-points`) across the SVG
            // boundary; the three readers parse the same bytes.
            "line_width_profile",
            // STATUS-jas row 53(b): a layer's optional colour (`jas:layer-color`).
            "layer_color",
            "layers_hidden_and_not_for_print",
        ];
        for name in &names {
            let json1 = read_fixture(&format!("expected/{}.json", name));
            let json1 = json1.trim();
            let doc = test_json_to_document(json1);
            let binary = document_to_binary(&doc, true);
            let doc2 = binary_to_document(&binary)
                .unwrap_or_else(|e| panic!("binary decode failed for '{}': {}", name, e));
            let json2 = document_to_test_json(&doc2);
            assert_eq!(json1, json2,
                "Binary round-trip '{}' failed: canonical JSON changed", name);
        }
    }

    /// The resolution of the SVG writer, in decimal places: `svg.rs::fmt`
    /// quantizes lengths with `(v * 10000.0).round() / 10000.0`.
    const SVG_WRITER_DP: i32 = 4;

    /// Compare two canonical-JSON documents AT THE SVG WRITER'S RESOLUTION,
    /// because the two sides reach this point through different formats and one
    /// of them has crossed a boundary JYH ruled is lossy on purpose.
    ///
    /// # Why this is not a silent tolerance
    ///
    /// `binary_read_python_fixtures` asserts *decoding the Python-written binary
    /// yields the same document as parsing the source SVG*. Binary stores
    /// lossless `f64`; SVG stores px at 4dp. A 1pt stroke goes out as `4/3 =
    /// 1.3333` and comes back as `1.3333 × 0.75 = 0.999975` — a 2.5e-5 gap that
    /// is not a defect but the px grid, and R2 ruled FOR 4dp on lengths
    /// precisely because they SETTLE there: `0.999975` is a fixpoint, not a
    /// drift, and `a_reopened_matrix_is_bit_identical_on_every_later_save_and_
    /// reopen` pins the same property for the matrix.
    ///
    /// Until 2026-08-02 the oracle also printed 4dp, so both sides rendered
    /// `1.0` and the assertion held — **by construction, not by correctness.**
    /// R3 took the oracle to 6dp so it could stop sharing its subject's
    /// quantizer, and this equivalence became false the moment it could be seen.
    ///
    /// It SHOULD be false. Asserting agreement below 1e-4 across a boundary the
    /// ruling calls not exactly invertible is asserting something already ruled
    /// untrue. So the comparison moves to the writer's resolution — and says so
    /// here, and names the boundary in its failure message, rather than
    /// loosening quietly and leaving the next reader to find a bare epsilon and
    /// wonder what it was hiding.
    ///
    /// Everything that is not a number is still compared EXACTLY.
    fn assert_docs_equal_at_writer_resolution(actual: &str, expected: &str, name: &str) {
        fn quantize(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Number(n) => {
                    if let Some(f) = n.as_f64() {
                        let s = 10f64.powi(SVG_WRITER_DP);
                        let q = (f * s).round() / s;
                        if let Some(num) = serde_json::Number::from_f64(q) {
                            *v = serde_json::Value::Number(num);
                        }
                    }
                }
                serde_json::Value::Array(a) => a.iter_mut().for_each(quantize),
                serde_json::Value::Object(o) => o.iter_mut().for_each(|(_, x)| quantize(x)),
                _ => {}
            }
        }

        // Identical bytes is the common case and needs no parsing.
        if actual == expected {
            return;
        }

        let mut a: serde_json::Value = serde_json::from_str(actual)
            .unwrap_or_else(|e| panic!("'{}': actual is not JSON: {}", name, e));
        let mut e: serde_json::Value = serde_json::from_str(expected)
            .unwrap_or_else(|e| panic!("'{}': expected is not JSON: {}", name, e));
        quantize(&mut a);
        quantize(&mut e);

        assert_eq!(
            a, e,
            "Python binary fixture '{}' disagrees with the SVG-parsed golden AT \
             THE SVG WRITER'S RESOLUTION ({} dp). A difference this large is a \
             real divergence, not the pt<->px grid: the lossy-boundary allowance \
             covers only differences below 1e-{}.\n  binary-decoded: {}\n  \
             svg-parsed    : {}",
            name, SVG_WRITER_DP, SVG_WRITER_DP, actual, expected
        );
    }

    /// Verify Rust can read the binary fixtures generated by Python.
    ///
    /// Compared at the SVG writer's resolution — see
    /// [`assert_docs_equal_at_writer_resolution`] for the ruling this rests on.
    #[test]
    fn binary_read_python_fixtures() {
        let names = [
            "line_basic", "rect_basic", "rect_with_stroke",
            "circle_basic", "ellipse_basic",
            "polyline_basic", "polygon_basic", "path_all_commands",
            "text_basic", "text_path_basic",
            "group_nested", "transform_translate", "transform_rotate",
            "multi_layer", "complex_document",
            // Stable identity (binary v2): id+name round-trip generically.
            "element_ids",
            // Live elements (Phase 2b): decode the Python-generated TAG_LIVE
            // bytes for reference + compound (cross-app byte pin).
            "live_reference_roundtrip", "live_compound_roundtrip",
            // A compound shape carrying its own stable id.
            "live_compound_id",
            // Row 512: files written before and after the compound schema mark.
            "compound_old_files",
            // Row 587: work saved with S, T and A commands in it, in a path and
            // in a text on a path, opens with the curves they stand for.
            "foreign_curves",
            // Symbols: a master in doc.symbols + an instance referencing it.
            "symbols_basic",
            // A reference carrying a non-identity instance transform (scale 2x).
            "reference_instance_transform",
        ];
        for name in &names {
            let bin_path = format!("{}/expected/{}.bin", FIXTURES, name);
            let bin_data = std::fs::read(&bin_path)
                .unwrap_or_else(|e| panic!("Failed to read {}: {}", bin_path, e));
            let doc = binary_to_document(&bin_data)
                .unwrap_or_else(|e| panic!("binary decode failed for '{}': {}", name, e));
            let actual = document_to_test_json(&doc);
            let expected = read_fixture(&format!("expected/{}.json", name));
            let expected = expected.trim();
            assert_docs_equal_at_writer_resolution(&actual, expected, name);
        }
    }

    /// Bootstrap helper: regenerate expected JSON for parse-equivalence
    /// fixtures after the canonical JSON schema changes (e.g., the tspan
    /// migration). Reads each SVG, emits canonical JSON, and writes it
    /// back to expected/{name}.json. Run with:
    ///   cargo test regenerate_parse_expected -- --nocapture --ignored
    #[test]
    #[ignore]
    fn regenerate_parse_expected() {
        let names = [
            "line_basic", "rect_basic", "rect_with_stroke",
            "circle_basic", "ellipse_basic",
            "polyline_basic", "polygon_basic", "path_all_commands",
            "text_basic", "text_path_basic",
            "group_nested", "transform_translate", "transform_rotate",
            "multi_layer", "complex_document",
            "text_with_tspans", "text_tspan_character_attrs", "text_xml_space_preserve", "text_path_with_tspans",
            // Import normalization: duplicate ids collapse to first-pre-order-wins.
            "dup_id_import",
            // The same normalization reaching INSIDE a live compound's operands.
            "dup_id_compound_operand",
            // A compound shape carrying its own stable id (round-trips through
            // all three codecs; id is the only common field SVG preserves for
            // live elements — name is intentionally excluded).
            "live_compound_id",
            // Row 512: files written before and after the compound schema mark.
            "compound_old_files", "compound_own_transform",
            // G1: the attribute-only twin of css_class_paint.svg. Its golden is
            // regenerated here; css_class_paint.json is a COPY of it, never a
            // regeneration (see `css_class_paint_goldens_are_one_document`).
            "css_class_paint_inlined",
            // Row 541: the twin of inherited_paint.svg, whose golden is a COPY
            // of this one, as the pair above.
            "inherited_paint_inlined",
            // Row 548: the twins of foreign_shapes.svg and foreign_text.svg,
            // as the pair above.
            "foreign_shapes_plain", "foreign_text_plain",
            // Row 550: the old spelling of text_lines_placed.svg, as the pair above.
            "text_lines",
            // Row 556: a text box's height, said and not said.
            "text_area_height",
            // Row 564: what a file keeps beyond shape and paint, and the twin of
            // foreign_hidden.svg, as the pairs above.
            "kept_looks", "kept_live", "foreign_hidden_plain",
            // Row 570: the twin of foreign_corners.svg, as the pairs above.
            "foreign_corners_plain",
            // Row 587: the twin of foreign_curves.svg, as the pairs above.
            "foreign_curves_plain",
            // Symbols P1 (SYMBOLS.md §10): a <defs> master (m1) + an instance
            // (<use> -> i1) parses to the canonical `symbols` array + the
            // layer's reference. Rust is the canonical generator.
            "symbols_basic",
            // Symbols P4 (SYMBOLS.md §4 / Fork F2): a <use> carrying
            // data-jas-instance-transform parses to a reference whose instance
            // `transform` field (emitted as `instance_transform`) is set,
            // distinct from common.transform.
            "reference_instance_transform",
            // LOCKSVG: `common.locked` across the SVG boundary.
            "locked_layer_and_element", "locked_all_kinds",
            // A Line's width profile (`jas:width-points`) across the SVG
            // boundary; the three readers parse the same bytes.
            "line_width_profile",
            // STATUS-jas row 53(b): a layer's optional colour (`jas:layer-color`).
            "layer_color",
            "layers_hidden_and_not_for_print",
        ];
        for name in &names {
            let svg = read_fixture(&format!("svg/{}.svg", name));
            let doc = svg_to_document(&svg);
            let actual = document_to_test_json(&doc);
            let path = format!("{}/expected/{}.json", FIXTURES, name);
            std::fs::write(&path, &actual)
                .unwrap_or_else(|e| panic!("Failed to write {}: {}", path, e));
            eprintln!("Regenerated: expected/{}.json", name);
        }
    }

    #[test]
    fn svg_roundtrip_all_fixtures() {
        let names = [
            "line_basic", "rect_basic", "rect_with_stroke",
            "circle_basic", "ellipse_basic",
            "polyline_basic", "polygon_basic", "path_all_commands",
            "text_basic", "text_path_basic",
            "group_nested", "transform_translate", "transform_rotate",
            "multi_layer", "complex_document",
            "text_with_tspans", "text_tspan_character_attrs", "text_xml_space_preserve", "text_path_with_tspans",
            // Live elements round-trip through SVG (Phase 2a): reference as
            // <use href>, compound as <g data-jas-live ...data-jas-operation>.
            "live_reference", "live_compound",
            // A compound shape carrying its own stable id (SVG preserves the
            // compound's id attribute through the round-trip).
            "live_compound_id",
            // Row 512: files written before and after the compound schema mark.
            "compound_old_files", "compound_own_transform",
            // Symbols P1: <defs> master + <use> instance round-trips through
            // SVG (SYMBOLS.md §5 / Fork S3) — defs masters import to symbols,
            // not layers, and re-export identically.
            "symbols_basic",
            // Symbols P4: the instance transform rides
            // data-jas-instance-transform on the <use> and round-trips through
            // SVG distinct from common.transform.
            "reference_instance_transform",
            // A NAMED compound and a NAMED <use> reference survive the SVG
            // boundary: the name maps to inkscape:label, which the reader
            // already lifted into common.name generically while the live
            // writer arms routed through a name-less attribute tail.
            "live_named",
            // LOCKSVG: the WRITE side. `assert_svg_parse` above pins the
            // reader; only a round trip can catch a writer arm that drops
            // `jas:locked`, because the reader would then read a file that
            // never carried it and agree with itself.
            "locked_layer_and_element", "locked_all_kinds",
            // A Line's width profile (`jas:width-points`) across the SVG
            // boundary; the three readers parse the same bytes.
            "line_width_profile",
            // STATUS-jas row 53(b): a layer's optional colour (`jas:layer-color`).
            "layer_color",
            "layers_hidden_and_not_for_print",
            // G1: a document whose paint arrives by CSS class re-exports it as
            // attributes, and that export reads back to the same document.
            "css_class_paint", "css_class_paint_inlined",
            "inherited_paint", "inherited_paint_inlined",
            "foreign_shapes", "foreign_shapes_plain", "foreign_text", "foreign_text_plain",
            "text_lines", "text_lines_placed", "text_area_height",
            "kept_looks", "kept_live", "foreign_hidden", "foreign_hidden_plain",
            "foreign_corners", "foreign_corners_plain",
        ];
        for name in &names {
            assert_svg_roundtrip(name);
        }
    }

    /// The SVG READ side of the live-element name, pinned against the shared
    /// golden rather than only against itself: `<g data-jas-live=...
    /// inkscape:label="hull">` and `<use ... inkscape:label="eye"/>` import
    /// with those names, and so do the two named operands.
    /// G1 (council 2026-10-01): CSS class selectors and inline `style` are
    /// honoured at import. `css_class_paint_inlined.svg` is the same document
    /// with each winning declaration written as a presentation attribute, read
    /// by the attribute path alone, so its golden is the DERIVATION of the class
    /// document's expected import. Both parse to that one golden.
    #[test]
    fn svg_parse_css_class_paint_inlined() {
        assert_svg_parse("css_class_paint_inlined");
    }

    #[test]
    fn svg_parse_css_class_paint() {
        assert_svg_parse("css_class_paint");
    }

    /// The class document's golden is a copy of its twin's, never regenerated
    /// from the class path: a regeneration would pin whatever the cascade did.
    #[test]
    fn css_class_paint_goldens_are_one_document() {
        assert_eq!(
            read_fixture("expected/css_class_paint.json"),
            read_fixture("expected/css_class_paint_inlined.json"),
        );
    }

    /// Row 541: paint a shape does not name is its group's, and a fill nobody
    /// names is black, as any viewer of the file draws it. The twin has each
    /// shape's paint written on it, so its golden is the expected import.
    #[test]
    fn svg_parse_inherited_paint() {
        assert_svg_parse("inherited_paint_inlined");
        assert_svg_parse("inherited_paint");
        assert_eq!(read_fixture("expected/inherited_paint.json"), read_fixture("expected/inherited_paint_inlined.json"));
    }

    /// Row 548: every shape and every word another program writes is in the
    /// import, where and as large as any viewer draws it. Each twin is the same
    /// document written as this app writes one, so its golden is the expected
    /// import of the foreign file.
    #[test]
    fn svg_parse_foreign_shapes() {
        assert_svg_parse("foreign_shapes_plain");
        assert_svg_parse("foreign_shapes");
        assert_eq!(read_fixture("expected/foreign_shapes.json"), read_fixture("expected/foreign_shapes_plain.json"));
    }

    /// Row 570: a shape drawn by name from a place the document does not keep,
    /// and a text that only looks like this app's, against a twin as above.
    #[test]
    fn svg_parse_foreign_corners() {
        assert_svg_parse("foreign_corners_plain");
        assert_svg_parse("foreign_corners");
        assert_eq!(read_fixture("expected/foreign_corners.json"), read_fixture("expected/foreign_corners_plain.json"));
    }

    /// Row 587: a curve that carries on from the last, and an arc, are opened as
    /// the curves they are, against a twin as above (Chrome draws the two alike).
    /// The pair is in no round trip: a file is written to four decimals, and the
    /// curves of an arc have more. `path_all_commands` makes the trip.
    #[test]
    fn svg_parse_foreign_curves() {
        assert_svg_parse("foreign_curves_plain");
        assert_svg_parse("foreign_curves");
        assert_eq!(read_fixture("expected/foreign_curves.json"), read_fixture("expected/foreign_curves_plain.json"));
    }

    /// What `test_fixtures/svg_save/what_comes_back.json` says of each file: it
    /// opens as that document, is saved as itself, and leaves nothing out.
    #[test]
    fn a_saved_file_opens_as_what_was_saved() {
        let all: serde_json::Value = serde_json::from_str(&read_fixture("svg_save/what_comes_back.json")).unwrap();
        let cases = all["cases"].as_array().unwrap();
        assert!(cases.len() >= 7);
        for case in cases {
            let (name, svg) = (&case["name"], case["svg"].as_str().unwrap());
            let doc = svg_to_document(svg);
            // The root's line says how large the drawing is, and there a real font
            // measures its letters otherwise than the width that tests count with.
            let below = |file: &str| file.lines().filter(|l| !l.starts_with("<svg ")).map(str::to_string).collect::<Vec<_>>();
            assert_eq!(below(&document_to_svg(&doc)), below(svg), "{name}");
            assert_eq!(document_to_test_json(&doc), case["document"].as_str().unwrap(), "{name}");
            assert_eq!(crate::geometry::svg::svg_unread_parts(svg), Vec::<&str>::new(), "{name}");
        }
    }

    /// Writes the files and documents of that corpus anew, from what jas makes
    /// of them. Read the difference before you keep it.
    #[test]
    #[ignore]
    fn generate_what_comes_back() {
        let mut all: serde_json::Value = serde_json::from_str(&read_fixture("svg_save/what_comes_back.json")).unwrap();
        for case in all["cases"].as_array_mut().unwrap() {
            let doc = svg_to_document(case["svg"].as_str().unwrap());
            case["svg"] = document_to_svg(&doc).into();
            case["document"] = document_to_test_json(&doc).into();
        }
        let path = format!("{}/svg_save/what_comes_back.json", FIXTURES);
        std::fs::write(path, serde_json::to_string_pretty(&all).unwrap() + "\n").unwrap();
    }

    /// Row 564: the file keeps everything, written byte for byte as the three
    /// programs write it and read back to the same document.
    #[test]
    fn a_saved_file_keeps_what_svg_has_no_shape_for() {
        for name in ["kept_looks", "kept_live"] {
            assert_svg_parse(name);
            let file = read_fixture(&format!("svg/{name}.svg"));
            assert_eq!(document_to_svg(&svg_to_document(&file)), file, "{name}.svg is written as it was read");
        }
        assert_svg_parse("foreign_hidden");
        assert_svg_parse("foreign_hidden_plain");
        assert_eq!(read_fixture("expected/foreign_hidden.json"), read_fixture("expected/foreign_hidden_plain.json"));
    }

    #[test]
    fn svg_parse_foreign_text() {
        assert_svg_parse("foreign_text_plain");
        assert_svg_parse("foreign_text");
        assert_eq!(read_fixture("expected/foreign_text.json"), read_fixture("expected/foreign_text_plain.json"));
    }

    /// Row 556: a text box opens as high as it was saved, and one whose file
    /// does not say gets room for its letters, accented or not.
    #[test]
    fn a_text_box_keeps_its_height() {
        use crate::geometry::element::Element;
        assert_svg_parse("text_area_height");
        let doc = svg_to_document(&read_fixture("svg/text_area_height.svg"));
        let heights: Vec<f64> = doc.layers[0].children().unwrap().iter()
            .map(|e| if let Element::Text(t) = &**e { t.height } else { panic!("expected a text") }).collect();
        assert_eq!(heights[0], 150.0);
        assert!(heights.len() == 4 && heights[1..].iter().all(|h| (h - 14.4).abs() < 1e-9), "{heights:?}");
    }

    /// Row 550: a text of several lines is saved with each line at its own
    /// place, as every program draws it, and opens as the text it was. The
    /// `<text>`s of text_lines_placed.svg are the bytes both ports write.
    #[test]
    fn a_text_of_several_lines_is_saved_line_by_line() {
        assert_svg_parse("text_lines");
        assert_svg_parse("text_lines_placed");
        assert_eq!(read_fixture("expected/text_lines.json"), read_fixture("expected/text_lines_placed.json"));
        let texts = |svg: &str| svg.lines().map(str::trim).filter(|l| l.starts_with("<text")).map(String::from).collect::<Vec<_>>();
        let saved = document_to_svg(&svg_to_document(&read_fixture("svg/text_lines.svg")));
        let (got, want) = (texts(&saved), texts(&read_fixture("svg/text_lines_placed.svg")));
        assert_eq!(want.len(), 15);
        for (g, w) in got.iter().zip(&want) { assert_eq!(g, w); }
        assert_eq!(got.len(), want.len());
    }

    #[test]
    fn svg_parse_live_named() {
        assert_svg_parse("live_named");
    }

    #[test]
    fn svg_parse_reference_instance_transform() {
        // <use href="#r1" id="i1" data-jas-instance-transform="matrix(2,0,0,2,0,0)">
        // imports as a reference whose instance `transform` field is scale(2,2)
        // (emitted as `instance_transform`), while common.transform stays null
        // (SYMBOLS.md §4 / Fork F2 — the two transforms are independent).
        assert_svg_parse("reference_instance_transform");
    }

    #[test]
    fn svg_parse_symbols_basic() {
        // The <defs> master (id="m1") imports into doc.symbols (NOT layers);
        // the <use href="#m1" id="i1"> imports as a live reference in the
        // layer. The canonical JSON shows the `symbols` array + the instance.
        // All apps parse it to the identical canonical JSON (SYMBOLS.md §10).
        assert_svg_parse("symbols_basic");
    }

    #[test]
    fn svg_parse_text_with_tspans() {
        assert_svg_parse("text_with_tspans");
    }

    /// A tspan's per-range character attributes (baseline shift, case,
    /// small caps, tracking, leading, language, ...) read from SVG.
    #[test]
    fn svg_parse_text_tspan_character_attrs() {
        assert_svg_parse("text_tspan_character_attrs");
    }

    #[test]
    fn svg_parse_text_xml_space_preserve() {
        assert_svg_parse("text_xml_space_preserve");
    }

    #[test]
    fn svg_parse_text_path_with_tspans() {
        assert_svg_parse("text_path_with_tspans");
    }

    #[test]
    fn svg_parse_line_basic() {
        assert_svg_parse("line_basic");
    }

    /// A4, the transport conformance corpus: every case of
    /// `operations/mcp_exchanges.json` replayed through `mcp::Session`. Swift's
    /// twin is `mcpExchanges`. Anti-vacuity: the corpus has cases, and every
    /// step's outgoing count is asserted (an empty expectation is a claim).
    #[test]
    fn mcp_exchanges() {
        use crate::mcp::{exchange_match as mcp_match, Session};
        let file: serde_json::Value = serde_json::from_str(&read_fixture("operations/mcp_exchanges.json")).unwrap();
        let cases = file["cases"].as_array().unwrap();
        assert!(cases.len() >= 8, "mcp_exchanges has {} cases", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let doc = svg_to_document(&read_fixture(&format!("svg/{}", case["setup_svg"].as_str().unwrap())));
            let settled: serde_json::Value = serde_json::from_str(&document_to_test_json(&doc)).unwrap();
            let mut session = Session::new(crate::document::model::Model::new(doc, None));
            for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
                let out = if let Some(msg) = step.get("client") {
                    session.handle(&msg.to_string())
                } else {
                    let pid = step["proposal"].as_str().unwrap_or("");
                    match step["artist"].as_str().unwrap() {
                        "accept" => session.artist_accept(pid),
                        "reject" => session.artist_reject(pid),
                        "undo" => session.artist_undo(),
                        "edit" => {
                            let ops = step["ops"].as_array().unwrap().clone();
                            session.artist_edit(|m| for op in &ops {
                                crate::document::op_apply::op_apply(m, op).expect("an edit op applies");
                            })
                        }
                        other => panic!("{name}: unknown artist act {other}"),
                    }
                };
                let got: Vec<serde_json::Value> = out.iter().map(|l| serde_json::from_str(l).unwrap()).collect();
                let want = step["expect"].as_array().unwrap();
                assert_eq!(want.len(), got.len(), "{name} step {i}: outgoing count; got {got:?}");
                for (k, (w, g)) in want.iter().zip(&got).enumerate() {
                    mcp_match(w, g, &settled, &format!("{name} step {i} message {k}"));
                }
            }
        }
    }

    #[test]
    fn svg_parse_rect_basic() {
        assert_svg_parse("rect_basic");
    }

    /// I1b-1: a gradient written as `jas:fill-gradient` / `jas:stroke-gradient`
    /// parses to the same canonical JSON in both ports: a linear fill with a
    /// midpoint and dither, and a radial stroke gradient. ⚠️ NO FREEFORM here,
    /// on purpose: this file joins the SVG corpus, whose every document must
    /// present on the Windows surface (`ffi_paint`'s row-DA arm), and a
    /// freeform gradient takes the legacy path there. Freeform is witnessed by
    /// each port's own SVG round-trip arm instead.
    #[test]
    fn svg_parse_gradient_fill_and_stroke() {
        assert_svg_parse("gradient_fill_and_stroke");
    }

    /// I1b-2: standard `<linearGradient>` / `<radialGradient>` paints import
    /// to the same canonical JSON in both ports: an objectBoundingBox linear
    /// fill on a STROKED rect (the box is the painter's, not the inflated
    /// bounds), a userSpaceOnUse linear fill, and a bare `url(#)` radial
    /// stroke. Each SVG span lies inside the jas ramp, so no stop is clipped
    /// and no colour is interpolated (JasSwift's hex stop cannot carry one).
    #[test]
    fn svg_parse_gradient_standard_import() {
        assert_svg_parse("gradient_standard_import");
    }

    /// A3b, at runtime: every verb `operations/op_vocabulary.json` declares
    /// reaches an arm of `op_apply` (its error, if any, is about its arguments,
    /// never `UnknownVerb`), and a verb the file does not declare is
    /// `UnknownVerb`. `scripts/check_op_vocabulary.py` sees the match; this
    /// sees what the match DOES with each name. Swift's twin is
    /// `opVocabularyEveryDeclaredVerbReachesAnArm`.
    #[test]
    fn op_vocabulary_every_declared_verb_reaches_an_arm() {
        use crate::document::op_apply::{op_apply, OpError};
        let file: serde_json::Value =
            serde_json::from_str(&read_fixture("operations/op_vocabulary.json")).unwrap();
        let verbs: Vec<String> = file["verbs"].as_object().unwrap().keys().cloned().collect();
        assert!(verbs.len() >= 40, "the vocabulary file is not vacuous: {}", verbs.len());
        let fresh = || crate::document::model::Model::new(crate::document::document::Document::default(), None);
        for v in &verbs {
            let r = op_apply(&mut fresh(), &serde_json::json!({"op": v}));
            assert!(!matches!(r, Err(OpError::UnknownVerb { .. })),
                    "{v} is declared and op_apply does not know it");
        }
        assert!(matches!(op_apply(&mut fresh(), &serde_json::json!({"op": "zz_not_a_verb"})),
                         Err(OpError::UnknownVerb { .. })), "the control: an undeclared verb is refused");
    }

    #[test]
    fn svg_parse_rect_with_stroke() {
        assert_svg_parse("rect_with_stroke");
    }

    #[test]
    fn svg_parse_circle_basic() {
        assert_svg_parse("circle_basic");
    }

    #[test]
    fn svg_parse_ellipse_basic() {
        assert_svg_parse("ellipse_basic");
    }

    #[test]
    fn svg_parse_polyline_basic() {
        assert_svg_parse("polyline_basic");
    }

    #[test]
    fn svg_parse_polygon_basic() {
        assert_svg_parse("polygon_basic");
    }

    #[test]
    fn svg_parse_path_all_commands() {
        assert_svg_parse("path_all_commands");
    }

    #[test]
    fn svg_parse_text_basic() {
        assert_svg_parse("text_basic");
    }

    #[test]
    fn svg_parse_text_path_basic() {
        assert_svg_parse("text_path_basic");
    }

    #[test]
    fn svg_parse_group_nested() {
        assert_svg_parse("group_nested");
    }

    #[test]
    fn svg_parse_transform_translate() {
        assert_svg_parse("transform_translate");
    }

    #[test]
    fn svg_parse_transform_rotate() {
        assert_svg_parse("transform_rotate");
    }

    #[test]
    fn svg_parse_multi_layer() {
        assert_svg_parse("multi_layer");
    }

    #[test]
    fn svg_parse_complex_document() {
        assert_svg_parse("complex_document");
    }

    // ---------------------------------------------------------------
    // LOCKSVG — `common.locked` survives the SVG boundary.
    //
    // Until 2026-07-28 it did not, in EITHER active port: this port's
    // `parse_common` hard-coded `locked: false` and had no writer at all;
    // JasSwift's Svg.swift contained zero occurrences of `locked`,
    // case-insensitive. Lock a layer, save, reopen — the protection was gone.
    // Every fixture in the shared corpus is SVG-seeded, so the corpus was
    // STRUCTURALLY BLIND to lock as a precondition and could gate nothing
    // about it (jas_dioxus/src/document/op_apply.rs said so in a doc comment).
    //
    // The spelling is ` jas:locked="true"` in the `urn:jas:1` namespace, the
    // same namespace and the same written-only-when-non-default shape as the
    // sibling CommonProps field `jas:tool-origin`.
    // ---------------------------------------------------------------

    #[test]
    fn svg_parse_locked_layer_and_element() {
        // The SEMANTIC vector, and the one the inherited-lock ruling
        // (transcripts/LAYER_STRUCTURE.md §13) needs to exist before it can be
        // gated at all: a LOCKED LAYER whose children carry no lock flag of
        // their own (inheritance, NOT materialization — the children stay
        // `locked: false` in the golden), plus a LOCKED ELEMENT sitting inside
        // an UNLOCKED layer.
        assert_svg_parse("locked_layer_and_element");
    }

    /// The SVG READ side of a Line's width profile, pinned against a shared
    /// golden: `codec_field_survival` round-trips each implementation through
    /// its OWN writer, so a writer and reader that agreed on a misspelling
    /// would pass it. Here all three readers parse the same bytes.
    #[test]
    fn svg_parse_line_width_profile() {
        assert_svg_parse("line_width_profile");
    }

    /// STATUS-jas row 53(b). Four layers: a colour, none (stays absent,
    /// never synthesised), an uppercase colour (stored lowercase), and an
    /// unparsable value (dropped, the layer kept). Mirrors the reference
    /// `test_svg_parse_layer_color` and Swift `svgParseLayerColor`.
    #[test]
    fn svg_parse_layer_color() {
        assert_svg_parse("layer_color");
    }

    /// Layers with a closed eye and with `jas:layer-print="false"`, one of them
    /// with a colour as well, so that the session file has both slots.
    #[test]
    fn svg_parse_layers_hidden_and_not_for_print() {
        assert_svg_parse("layers_hidden_and_not_for_print");
    }

    #[test]
    fn svg_parse_locked_all_kinds() {
        // The WRITER-ARM CENSUS. One locked instance of every element kind
        // that has an SVG read path — line, rect, circle, ellipse, polyline,
        // polygon, path, text, text-on-path, group, layer, <use> reference,
        // compound shape — plus a <defs> symbol master and a top-level bare
        // <g> that the importer PROMOTES to a Layer (that promotion rebuilds
        // the container field by field in JasSwift, which is exactly where the
        // Swift copy-site omission class strikes). A writer arm that forgets
        // the attribute cannot hide behind a sibling arm that remembers it.
        //
        // NOT covered, stated rather than implied: the `recorded` and
        // `generated` live kinds, which NEITHER port can read back from SVG at
        // all (they import as plain Groups), so no round-trip fixture can
        // watch their writer arms.
        assert_svg_parse("locked_all_kinds");
    }

    #[test]
    fn svg_parse_dup_id_import() {
        // Import normalizes duplicate ids to the unique-id invariant:
        // first pre-order occurrence keeps the id, later ones are cleared
        // (REFERENCE_GRAPH.md §2.5). All apps normalize identically.
        assert_svg_parse("dup_id_import");
    }

    #[test]
    fn svg_parse_dup_id_compound_operand() {
        // The same §2.5 normalization, reaching INSIDE a live compound's
        // operands — the operands are real elements carrying their own
        // common.id, so they are part of the one document-wide id space.
        // The vector pins both directions of that: the operand whose id
        // repeats an earlier layer child is CLEARED, and the operand id that
        // is first-seen ENTERS the seen set, so a later layer child repeating
        // it is cleared in turn.
        assert_svg_parse("dup_id_compound_operand");
    }

    #[test]
    fn svg_parse_live_reference() {
        // <use href="#id"> imports as a live reference (Phase 2a / F-svg-use);
        // all apps parse it to the identical canonical JSON.
        assert_svg_parse("live_reference");
    }

    #[test]
    fn svg_parse_live_compound_id() {
        // A compound shape with id="c1" imports as a CompoundShape whose
        // common.id is set — the compound is now a valid reference target.
        assert_svg_parse("live_compound_id");
    }

    #[test]
    fn svg_parse_compound_schemas() {
        // Row 512. A compound shape saved before the schema mark has the
        // transform MAKE copied onto its wrapper taken off again; one saved
        // with the mark keeps its own transform, name and paint.
        assert_svg_parse("compound_old_files");
        assert_svg_parse("compound_own_transform");
    }

    #[test]
    fn svg_parse_live_compound() {
        // <g data-jas-live="compound_shape" data-jas-operation=...> imports as
        // a CompoundShape (not a demoted Group) with its operation preserved.
        assert_svg_parse("live_compound");
    }

    // ---------------------------------------------------------------
    // Algorithm test vectors
    // ---------------------------------------------------------------

    #[test]
    fn algorithm_hit_test_vectors() {
        let json_str = read_fixture("algorithms/hit_test.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str)
            .expect("Failed to parse hit_test.json");

        for tc in tests.as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let func = tc["function"].as_str().unwrap();
            let args: Vec<f64> = tc["args"].as_array().unwrap()
                .iter().map(|v| v.as_f64().unwrap()).collect();
            let expected = tc["expected"].as_bool().unwrap();

            let filled = tc["filled"].as_bool().unwrap_or(false);
            let polygon: Vec<(f64, f64)> = tc["polygon"].as_array()
                .map(|pts| pts.iter().map(|p| {
                    let a = p.as_array().unwrap();
                    (a[0].as_f64().unwrap(), a[1].as_f64().unwrap())
                }).collect())
                .unwrap_or_default();

            let actual = match func {
                "point_in_rect" =>
                    hit_test::point_in_rect(args[0], args[1], args[2], args[3], args[4], args[5]),
                "segments_intersect" =>
                    hit_test::segments_intersect(args[0], args[1], args[2], args[3],
                                                 args[4], args[5], args[6], args[7]),
                "segment_intersects_rect" =>
                    hit_test::segment_intersects_rect(args[0], args[1], args[2], args[3],
                                                      args[4], args[5], args[6], args[7]),
                "rects_intersect" =>
                    hit_test::rects_intersect(args[0], args[1], args[2], args[3],
                                              args[4], args[5], args[6], args[7]),
                "circle_intersects_rect" =>
                    hit_test::circle_intersects_rect(args[0], args[1], args[2],
                                                     args[3], args[4], args[5], args[6], filled),
                "ellipse_intersects_rect" =>
                    hit_test::ellipse_intersects_rect(args[0], args[1], args[2], args[3],
                                                      args[4], args[5], args[6], args[7], filled),
                "point_in_polygon" =>
                    hit_test::point_in_polygon(args[0], args[1], &polygon),
                // Element-level marquee / lasso: `element` is a test-JSON
                // element, `args` the marquee rect x/y/w/h, `polygon` the
                // lasso outline.
                "element_intersects_rect" => {
                    let elem = crate::geometry::test_json::parse_element(&tc["element"]);
                    hit_test::element_intersects_rect(&elem, args[0], args[1], args[2], args[3])
                }
                "element_intersects_polygon" => {
                    let elem = crate::geometry::test_json::parse_element(&tc["element"]);
                    hit_test::element_intersects_polygon(&elem, &polygon)
                }
                _ => panic!("Unknown function: {}", func),
            };

            assert_eq!(actual, expected,
                "Hit test '{}' failed: expected {}, got {}", name, expected, actual);
        }
    }

    /// The identity moves no point, so every null-transform element vector in
    /// the shared hit-test corpus must answer the same with an identity
    /// transform. An element WITH a transform takes the polygon path, so a
    /// kind that either path forgets answers differently the moment it gains
    /// one (TRANSFORMHIT, `d464b3b0`). The corpus pins explicit control pairs
    /// for some kinds; this is the property over every element vector in it.
    /// Mirrors `test_identity_transform_changes_no_answer_over_the_shared_corpus`
    /// in jas/algorithms/hit_test_test.py, which found 9 of 31 disagreeing in
    /// the reference before its arms were ported.
    #[test]
    fn hit_test_identity_transform_changes_no_answer() {
        let json_str = read_fixture("algorithms/hit_test.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str)
            .expect("Failed to parse hit_test.json");
        let identity = serde_json::json!(
            {"a": 1.0, "b": 0.0, "c": 0.0, "d": 1.0, "e": 0.0, "f": 0.0});
        let mut checked = 0;
        for tc in tests.as_array().unwrap() {
            let func = tc["function"].as_str().unwrap();
            if func != "element_intersects_rect" && func != "element_intersects_polygon" {
                continue;
            }
            if !tc["element"]["transform"].is_null() {
                continue;
            }
            let mut moved = tc["element"].clone();
            moved["transform"] = identity.clone();
            let plain = crate::geometry::test_json::parse_element(&tc["element"]);
            let ident = crate::geometry::test_json::parse_element(&moved);
            assert!(ident.transform().is_some(),
                "{}: the identity did not reach the element", tc["name"]);
            let (a, b) = if func == "element_intersects_rect" {
                let r: Vec<f64> = tc["args"].as_array().unwrap()
                    .iter().map(|v| v.as_f64().unwrap()).collect();
                (hit_test::element_intersects_rect(&plain, r[0], r[1], r[2], r[3]),
                 hit_test::element_intersects_rect(&ident, r[0], r[1], r[2], r[3]))
            } else {
                let poly: Vec<(f64, f64)> = tc["polygon"].as_array().unwrap().iter()
                    .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
                    .collect();
                (hit_test::element_intersects_polygon(&plain, &poly),
                 hit_test::element_intersects_polygon(&ident, &poly))
            };
            assert_eq!(a, b, "{}: {} with no transform, {} with the identity",
                tc["name"], a, b);
            checked += 1;
        }
        // A floor, not a pin: an added vector passes, a lost enumeration does not.
        assert!(checked >= 32,
            "only {} null-transform element vectors reached", checked);
    }

    /// The `number_input` COMMIT corpus: typed text → the value written to
    /// state, or nothing at all. Acceptance goldens are derived from the live
    /// reference's numeric-string coercion (see the fixture's `_doc`); the
    /// clamp goldens are the widget's declared-bounds rule. Mirrored by Swift's
    /// `algorithmNumberCommitVectors`, and run port-against-port by
    /// `scripts/cross_language_algorithms.py --algo number_commit`.
    #[test]
    fn algorithm_number_commit_vectors() {
        use crate::interpreter::widget_commit::number_input_commit;
        let json_str = read_fixture("algorithms/number_commit.json");
        let doc: serde_json::Value =
            serde_json::from_str(&json_str).expect("Failed to parse number_commit.json");
        let vectors = doc["vectors"].as_array().expect("number_commit.json has no vectors");
        assert!(!vectors.is_empty(), "number_commit.json is empty");

        for tc in vectors {
            let name = tc["name"].as_str().unwrap();
            let text = tc["text"].as_str().unwrap();
            let min = tc.get("min").and_then(|v| v.as_f64());
            let max = tc.get("max").and_then(|v| v.as_f64());
            let expected = tc["expected"].as_f64();
            assert_eq!(
                number_input_commit(text, min, max),
                expected,
                "number_commit '{}': text {:?} with min {:?} max {:?}",
                name, text, min, max,
            );
        }
    }

    /// The colour bar corpus: a point normalized to [0,1]^2 -> the colour the
    /// bar shows there. Goldens derived from the spec's formula
    /// (`scripts/derive_color_bar_goldens.py`). Mirrored by Swift's
    /// `algorithmColorBarVectors` and the reference's `test_color_bar.py`, and
    /// run port-against-port by `scripts/cross_language_algorithms.py --algo color_bar`.
    #[test]
    fn algorithm_color_bar_vectors() {
        use crate::interpreter::color_util::color_bar_hex;
        let doc: serde_json::Value = serde_json::from_str(&read_fixture("algorithms/color_bar.json"))
            .expect("Failed to parse color_bar.json");
        let vectors = doc["vectors"].as_array().expect("color_bar.json has no vectors");
        assert!(vectors.len() >= 12, "color_bar.json has {} vectors", vectors.len());
        for tc in vectors {
            let (u, v) = (tc["u"].as_f64().unwrap(), tc["v"].as_f64().unwrap());
            assert_eq!(color_bar_hex(u, v), tc["expected"].as_str().unwrap(),
                       "color_bar '{}': ({u}, {v})", tc["name"]);
        }
    }

    /// A word and the colour it names: typed in a hex box (`typed_hex`), and read by the
    /// expression language (`parse_hex`). Mirrored by Swift's `algorithmTypedHexVectors`
    /// and the reference's `test_typed_hex.py`.
    #[test]
    fn algorithm_typed_hex_vectors() {
        use crate::interpreter::color_util::{parse_hex, rgb_to_hex, typed_hex};
        let doc: serde_json::Value = serde_json::from_str(&read_fixture("algorithms/typed_hex.json"))
            .expect("Failed to parse typed_hex.json");
        let vectors = doc["vectors"].as_array().expect("typed_hex.json has no vectors");
        assert!(vectors.len() >= 22, "typed_hex.json has {} vectors", vectors.len());
        let spell = |c: Option<(u8, u8, u8)>| serde_json::json!(c.map(|(r, g, b)| rgb_to_hex(r, g, b)));
        let wrong: Vec<String> = vectors.iter().filter_map(|v| {
            let text = v["text"].as_str().unwrap();
            let got = [spell(typed_hex(text, false)), spell(typed_hex(text, true)), spell(Some(parse_hex(text)))];
            let want = [v["typed"].clone(), v["web_safe"].clone(), v["parsed"].clone()];
            (got != want).then(|| format!("{}: got {got:?}, want {want:?}", v["name"]))
        }).collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The Color Picker's two picks (`strip_value`, `gradient_sb`): a
    /// normalized point -> the value written. Goldens derived from the spec's
    /// formula (`scripts/derive_picker_picks_goldens.py`). `expected` within
    /// 1e-9; `written` is the pick's `.round()`, half away from zero. Mirrored
    /// by Swift's `algorithmPickerPicksVectors` and the reference's
    /// `test_picker_picks.py`.
    #[test]
    fn algorithm_picker_picks_vectors() {
        use crate::interpreter::color_util::{gradient_sb, strip_value};
        let doc: serde_json::Value = serde_json::from_str(&read_fixture("algorithms/picker_picks.json"))
            .expect("Failed to parse picker_picks.json");
        let vectors = doc["vectors"].as_array().expect("picker_picks.json has no vectors");
        let (mut strips, mut fields) = (0, 0);
        for tc in vectors {
            let name = tc["name"].as_str().unwrap();
            let v = tc["v"].as_f64().unwrap();
            match tc["function"].as_str().unwrap() {
                "strip_value" => {
                    strips += 1;
                    let got = strip_value(v, tc["max"].as_f64().unwrap());
                    let want = tc["expected"].as_f64().unwrap();
                    assert!((got - want).abs() < 1e-9, "strip_value '{name}': {got}, corpus pins {want}");
                    assert_eq!(got.round() as i64, tc["written"].as_i64().unwrap(), "strip_value '{name}' written");
                }
                "gradient_sb" => {
                    fields += 1;
                    let (s, b) = gradient_sb(tc["u"].as_f64().unwrap(), v);
                    let want = tc["expected"].as_array().unwrap();
                    let (ws, wb) = (want[0].as_f64().unwrap(), want[1].as_f64().unwrap());
                    assert!((s - ws).abs() < 1e-9 && (b - wb).abs() < 1e-9,
                            "gradient_sb '{name}': ({s}, {b}), corpus pins ({ws}, {wb})");
                    let written = tc["written"].as_array().unwrap();
                    assert_eq!((s.round() as i64, b.round() as i64),
                               (written[0].as_i64().unwrap(), written[1].as_i64().unwrap()),
                               "gradient_sb '{name}' written");
                }
                other => panic!("picker_picks '{name}': unknown function {other}"),
            }
        }
        assert!(strips >= 8 && fields >= 8, "picker_picks.json has {strips} strip and {fields} field vectors");
    }

    /// The `options` corpus (SCHEMA.md, `options`): how a literal list reads
    /// and what a commit of each text accepts. A bare `separator` is a divider
    /// and NEVER a value. Authored from the schema text, because every reader
    /// accepted `separator` as a committed value when it was written.
    /// Mirrored by Swift's `algorithmOptionRowsVectors` and the reference's
    /// `test_the_shared_option_rows_corpus`.
    #[test]
    fn algorithm_option_rows_vectors() {
        use crate::interpreter::widget_commit::{option_rows, parse_commit};
        let json_str = read_fixture("algorithms/option_rows.json");
        let doc: serde_json::Value =
            serde_json::from_str(&json_str).expect("Failed to parse option_rows.json");
        let vectors = doc["vectors"].as_array().expect("option_rows.json has no vectors");
        assert!(vectors.len() >= 8, "option_rows.json is short: {}", vectors.len());

        let (mut commits, mut dividers) = (0usize, 0usize);
        for tc in vectors {
            let name = tc["name"].as_str().unwrap();
            let rows = option_rows(&tc["options"]).unwrap_or_else(|| panic!("{name}: no rows"));
            assert_eq!(serde_json::Value::Array(rows), tc["rows"], "option_rows '{name}'");
            dividers += tc["rows"].as_array().unwrap().iter().filter(|r| r["kind"] == "separator").count();
            let widget = serde_json::json!({"type": "select", "options": tc["options"]});
            for c in tc["commits"].as_array().unwrap() {
                let text = c["text"].as_str().unwrap();
                let want = if c["accepted"] == true { Some(c["value"].clone()) } else { None };
                assert_eq!(parse_commit(&widget, text), want, "option_rows '{name}': commit {text:?}");
                commits += 1;
            }
        }
        assert!(commits > 10 && dividers >= 3, "vacuous: {commits} commits, {dividers} dividers");
        // Computed options have no declared rows.
        assert_eq!(option_rows(&serde_json::json!("state.font_families")), None);
    }

    /// The colour-conversion corpus: the four primitives every port's Color
    /// panel is built out of, goldens derived from the spec formulas rather than
    /// captured from a port.
    ///
    /// The `panel_channels` family is the one that matters most. It pins the
    /// ORDER the panel's channel derivation applies the conversions in —
    /// quantise the float colour to three 8-bit values FIRST, then convert
    /// those — which is the contract Swift's overlay broke by asking the float
    /// colour for its own h/s/b instead (COLORTIERS, 2026-07-26). Mirrored by
    /// Swift's `algorithmColorConvertVectors`, and run port-against-port by
    /// `scripts/cross_language_algorithms.py --algo color_convert`.
    #[test]
    fn algorithm_color_convert_vectors() {
        use crate::interpreter::color_util as cu;
        let json_str = read_fixture("algorithms/color_convert.json");
        let doc: serde_json::Value = serde_json::from_str(&json_str)
            .expect("Failed to parse color_convert.json");
        let vectors = doc["vectors"].as_array().expect("color_convert.json has no vectors");
        assert!(!vectors.is_empty(), "color_convert.json is empty");

        let ints = |v: &serde_json::Value| -> Vec<i64> {
            v.as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect()
        };
        let floats = |v: &serde_json::Value| -> Vec<f64> {
            v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
        };

        for tc in vectors {
            let name = tc["name"].as_str().unwrap();
            match tc["function"].as_str().unwrap() {
                "rgb_to_hsb" => {
                    let a = ints(&tc["rgb"]);
                    let (h, s, b) = cu::rgb_to_hsb(a[0] as u8, a[1] as u8, a[2] as u8);
                    assert_eq!(vec![h as i64, s as i64, b as i64], ints(&tc["expected"]),
                        "color_convert '{}': rgb_to_hsb", name);
                }
                "hsb_to_rgb" => {
                    let a = floats(&tc["hsb"]);
                    let (r, g, b) = cu::hsb_to_rgb(a[0], a[1], a[2]);
                    assert_eq!(vec![r as i64, g as i64, b as i64], ints(&tc["expected"]),
                        "color_convert '{}': hsb_to_rgb", name);
                }
                "rgb_to_cmyk" => {
                    let a = ints(&tc["rgb"]);
                    let (c, m, y, k) = cu::rgb_to_cmyk(a[0] as u8, a[1] as u8, a[2] as u8);
                    assert_eq!(vec![c as i64, m as i64, y as i64, k as i64],
                        ints(&tc["expected"]), "color_convert '{}': rgb_to_cmyk", name);
                }
                "panel_channels" => {
                    let a = floats(&tc["float_rgb"]);
                    let got = cu::panel_channels(a[0], a[1], a[2]);
                    let want = tc["expected"].as_object().unwrap();
                    let pairs: [(&str, i64); 10] = [
                        ("r", got.r as i64), ("g", got.g as i64), ("bl", got.bl as i64),
                        ("h", got.h as i64), ("s", got.s as i64), ("b", got.b as i64),
                        ("c", got.c as i64), ("m", got.m as i64), ("y", got.y as i64),
                        ("k", got.k as i64),
                    ];
                    for (key, value) in pairs {
                        assert_eq!(value, want[key].as_i64().unwrap(),
                            "color_convert '{}': panel_channels.{}", name, key);
                    }
                    assert_eq!(got.hex, want["hex"].as_str().unwrap(),
                        "color_convert '{}': panel_channels.hex", name);
                }
                other => panic!("Unknown color_convert function: {}", other),
            }
        }
    }

    // ---------------------------------------------------------------
    // Operation equivalence tests
    // ---------------------------------------------------------------

    /// Shared op-dispatch envelope spanning the two harness op vocabularies
    /// (OP_LOG.md §2 Fork 5 / §12, "Layout-op unification"). It pins, at the
    /// TRAIT level, the contract that document ops and layout ops share — the
    /// `parse -> apply -> serialize` envelope — so a THIRD op vocabulary cannot
    /// entrench as yet another bespoke driver: a new world conforms to `OpWorld`
    /// and reuses the unified runner below.
    ///
    /// Deliberately generic-over-`State` (NOT a `dyn` object): the two state
    /// types — `Model` and `WorkspaceLayout` — are genuinely different and MUST
    /// NOT merge. The trait spans ONLY the per-op envelope; the journal /
    /// transaction brackets / undo / `checkpoint_equivalence` gate stay
    /// DOCUMENT-ONLY on `Model` (in `run_operation_model` / `assert_operation_test`)
    /// and are intentionally NOT on the trait — removing `OpWorld` would leave
    /// document journaling/undo/gate byte-for-byte unchanged and would not
    /// require layout to invent ids/journal/undo.
    ///
    /// Markers are zero-sized and never instantiated; the methods are
    /// associated functions keyed off the marker type parameter `W`.
    trait OpWorld {
        /// The mutable state one op is applied to (`Model` or `WorkspaceLayout`).
        type State;
        /// Apply one primitive op to the state. Returns the op's resolved
        /// `targets` (Fork 4 merge metadata). The unified runner does not
        /// consume the return — the document world's targets already live in
        /// the journal (read there by the gate), and the layout world has no
        /// `common.id` targets — so both impls honestly return `Vec::new()`;
        /// the return is part of the trait shape for a future third vocabulary.
        fn apply(state: &mut Self::State, op: &serde_json::Value) -> Vec<String>;
        /// Serialize the state to canonical, byte-comparable test JSON.
        fn to_test_json(state: &Self::State) -> String;
        /// The op verbs this world dispatches (documentation / introspection;
        /// lets the trait-level test assert each world's vocabulary is wired).
        fn verbs() -> &'static [&'static str];
    }

    /// Document op vocabulary (OP_LOG.md §4). `State = Model`; `apply` delegates
    /// to the production `op_apply` dispatcher unchanged (so the journal,
    /// `record_op` site, and `targets` are byte-identical to the runtime path),
    /// then returns `Vec::new()` — the targets already live on the just-recorded
    /// op in the journal, where the `checkpoint_equivalence` gate reads them, so
    /// surfacing them again here would be redundant and is deliberately avoided
    /// to keep `op_apply`'s signature/behavior untouched.
    struct DocumentOps;
    impl OpWorld for DocumentOps {
        type State = Model;
        fn apply(model: &mut Model, op: &serde_json::Value) -> Vec<String> {
            let result = crate::document::op_apply::op_apply(model, op);
            assert_op_result(op, result);
            Vec::new()
        }
        fn to_test_json(model: &Model) -> String {
            document_to_test_json(model.document())
        }
        fn verbs() -> &'static [&'static str] {
            // Indicative document verbs (the operations/*.json corpus is the
            // exhaustive contract); enough to assert the world is wired.
            &["snapshot", "undo", "redo", "set_attr", "delete_at", "insert_at"]
        }
    }

    /// The ONE generic op-test runner (OP_LOG.md §2 Fork 5 / §12): apply each op
    /// in `ops` to `state` via `W::apply`, then serialize via `W::to_test_json`.
    /// This is the single dispatch+serialize core both the document and the
    /// layout fixture paths share — the near-identical shape the two drivers
    /// (`run_operation_test` and `run_workspace_operation_test`) previously
    /// duplicated. Document-only concerns — the begin/commit transaction
    /// brackets and the `checkpoint_equivalence` gate — stay in the document
    /// driver (`run_operation_model` / `assert_operation_test`) AROUND this core,
    /// not on the trait; the layout driver calls it directly.
    fn run_ops_test<W: OpWorld>(state: &mut W::State, ops: &[serde_json::Value]) -> String {
        for op in ops {
            let _targets = W::apply(state, op);
        }
        W::to_test_json(state)
    }

    /// The S3 error-channel contract, asserted on every fixture op the harness
    /// dispatches: an op carrying `expected_error` (the bare class name, e.g.
    /// `"MissingTarget"`) must Err with exactly that class; an op without it
    /// must be Ok. Detail payloads (param names / ids) are diagnostics only —
    /// the cross-language assertion is the class name string.
    fn assert_op_result(
        op: &serde_json::Value,
        result: Result<(), crate::document::op_apply::OpError>,
    ) {
        let verb = op["op"].as_str().unwrap_or("<no-verb>");
        match op.get("expected_error").and_then(|v| v.as_str()) {
            Some(expected) => match result {
                Err(e) => assert_eq!(
                    e.class_name(),
                    expected,
                    "op '{verb}': expected error class {expected}, got {e}"
                ),
                Ok(()) => panic!("op '{verb}': expected error class {expected}, got Ok"),
            },
            None => {
                if let Err(e) = result {
                    panic!("op '{verb}' unexpectedly errored: {e}");
                }
            }
        }
    }

    /// Thin harness shim over the production dispatcher (OP_LOG.md §9,
    /// Increment 3b-B): both the `#[cfg(test)]` cross-language harness and the
    /// production effect path go through the SAME `op_apply` module and the SAME
    /// `record_op` site, so this lift is behavior-preserving (the operations
    /// fixtures stay byte-green) and `targets` is recorded identically on both
    /// paths. Promoting the dispatcher out of `#[cfg(test)]` also hardened its
    /// param parsing so production input can't panic. The envelope additionally
    /// asserts the S3 error-channel contract per op (`assert_op_result`).
    fn apply_op(model: &mut Model, op: &serde_json::Value) {
        // Route through the shared `OpWorld` envelope so the document dispatch
        // path and the unified runner are the SAME code (DocumentOps::apply
        // delegates to `op_apply` unchanged). targets live in the journal.
        let _ = <DocumentOps as OpWorld>::apply(model, op);
    }

    /// Run a fixture and return the resulting Model (with its journal). Two
    /// fixture shapes (OP_LOG.md §5):
    ///   - `txns: [{name?, ops:[...]}, ...]` + optional `history: ["undo"|"redo"]`
    ///     — the journal-native form: each transaction commits explicitly, then
    ///     history navigation positions the cursor. `snapshot`/`undo`/`redo` are
    ///     NOT ops here (history navigation, not the op vocabulary).
    ///   - legacy `ops: [...]` — one implicit outer transaction (so non-undoable
    ///     ops like `select_rect`, whose selection IS serialized state per §7,
    ///     are captured); an embedded `snapshot` op opens its own boundaries.
    fn run_operation_model(tc: &serde_json::Value) -> Model {
        run_operation_model_from(setup_document(tc), tc)
    }

    /// The setup document a vector names, through whichever of the two doors
    /// it declares.
    ///
    /// `setup_svg` is the corpus-wide default. `setup_test_json` exists
    /// because the SVG codec has NO counterpart for a mask, a blend mode or a
    /// stroke alignment and no port writes a jas: extension for the gradients,
    /// the stroke brush or the width profile (the `svg` column of
    /// test_fixtures/expected/codec_field_survival.json) — so a corpus whose
    /// only door is SVG can never place those on a BYSTANDER, which is exactly
    /// the class EDIT_SEMANTICS_FREEZE.md T4 exists to watch. The canonical
    /// test JSON carries all twelve, so it is the door that can express the
    /// setup the law needs.
    fn setup_document(tc: &serde_json::Value) -> crate::document::document::Document {
        if let Some(name) = tc.get("setup_test_json").and_then(|v| v.as_str()) {
            test_json_to_document(&read_fixture(&format!("expected/{name}")))
        } else {
            svg_to_document(&read_fixture(&format!(
                "svg/{}", tc["setup_svg"].as_str().unwrap())))
        }
    }

    fn run_operation_model_from(
        doc: crate::document::document::Document,
        tc: &serde_json::Value,
    ) -> Model {
        let mut model = Model::new(doc, None);

        if let Some(txns) = tc.get("txns").and_then(|v| v.as_array()) {
            for txn in txns {
                model.begin_txn();
                if let Some(name) = txn.get("name").and_then(|v| v.as_str()) {
                    model.name_txn(name);
                }
                for op in txn["ops"].as_array().unwrap() {
                    apply_op(&mut model, op);
                }
                model.commit_txn();
                // OP_LOG.md Increment 3a: a `label` on a transaction marks a
                // version point — label_version stamps it onto the committed
                // transaction so it serializes into the journal artifact.
                if let Some(label) = txn.get("label").and_then(|v| v.as_str()) {
                    model.label_version(label);
                }
            }
            if let Some(history) = tc.get("history").and_then(|v| v.as_array()) {
                for h in history {
                    match h.as_str() {
                        Some("undo") => model.undo(),
                        Some("redo") => model.redo(),
                        other => panic!("unknown history directive: {other:?}"),
                    }
                }
            }
        } else if tc.get("unbracketed").and_then(|v| v.as_bool()) == Some(true) {
            for op in tc["ops"].as_array().unwrap() {
                apply_op(&mut model, op);
                if model.in_txn() {
                    model.commit_txn();
                }
            }
        } else {
            // Flat-`ops` form: one implicit outer transaction. The per-op
            // dispatch + serialize goes through the unified `run_ops_test`
            // runner (shared with the layout world); the begin/commit brackets
            // are the DOCUMENT-ONLY concern that wraps it. The returned JSON is
            // discarded here — `assert_operation_test` re-serializes the model
            // it owns, after which the gate replays the journal — but routing
            // the apply loop through `run_ops_test` puts the shared runner on
            // the live document path on every build configuration.
            model.begin_txn();
            let _ = run_ops_test::<DocumentOps>(&mut model, tc["ops"].as_array().unwrap());
            model.commit_txn();
        }
        model
    }

    fn run_operation_test(tc: &serde_json::Value) -> String {
        <DocumentOps as OpWorld>::to_test_json(&run_operation_model(tc))
    }

    /// `checkpoint_equivalence` gate (OP_LOG.md §6): replay the applied prefix
    /// of the journal from `setup_svg` and return its canonical JSON. Must be
    /// byte-identical to the snapshot-path document.
    fn replay_journal(
        setup_svg_name: &str,
        journal: &[crate::document::op_log::Transaction],
        head: usize,
    ) -> String {
        let setup_svg = read_fixture(&format!("svg/{}", setup_svg_name));
        let doc = svg_to_document(&setup_svg);
        let mut model = Model::new(doc, None);
        for txn in &journal[0..head] {
            for op in &txn.ops {
                // S3 strengthening: journals only ever contain succeeded ops,
                // so every replayed op must be Ok (an Err here means an op that
                // was rejected at apply time somehow reached record_op — a
                // broken Err⇔skipped-before-record_op invariant).
                crate::document::op_apply::op_apply(&mut model, &op.params)
                    .unwrap_or_else(|e| {
                        panic!(
                            "journal replay: op '{}' errored ({e}) — journals \
                             only contain succeeded ops",
                            op.op
                        )
                    });
            }
        }
        <DocumentOps as OpWorld>::to_test_json(&model)
    }

    fn assert_operation_test(tc: &serde_json::Value) {
        let name = tc["name"].as_str().unwrap();
        let expected_file = tc["expected_json"].as_str().unwrap();
        let expected = read_fixture(&format!("operations/{}", expected_file));
        let expected = expected.trim();
        let model = run_operation_model(tc);
        let actual = <DocumentOps as OpWorld>::to_test_json(&model);

        if actual != expected {
            eprintln!("=== EXPECTED ({}) ===", name);
            eprintln!("{}", expected);
            eprintln!("=== ACTUAL ({}) ===", name);
            eprintln!("{}", actual);
            panic!("Operation test '{}' failed: canonical JSON mismatch", name);
        }

        if let Some(want_undo) = tc.get("expected_can_undo").and_then(|v| v.as_bool()) {
            assert_eq!(
                model.can_undo(),
                want_undo,
                "Operation test '{name}': can_undo is {}, expected {want_undo}",
                model.can_undo()
            );
        }

        if let Some(want_summary) = tc.get("expected_fill_summary").and_then(|v| v.as_str()) {
            use crate::document::controller::{selection_fill_summary, FillSummary};
            let got = match selection_fill_summary(model.document()) {
                FillSummary::NoSelection => "no_selection".to_string(),
                FillSummary::Mixed => "mixed".to_string(),
                FillSummary::Uniform(None) => "uniform:none".to_string(),
                FillSummary::Uniform(Some(f)) => {
                    if (f.opacity - 1.0).abs() < 1e-6 {
                        format!("uniform:#{}", f.color.to_hex())
                    } else {
                        format!("uniform:#{}@{:.2}", f.color.to_hex(), f.opacity)
                    }
                }
            };
            assert_eq!(
                got, want_summary,
                "Operation test '{name}': fill summary is '{got}', expected '{want_summary}'"
            );
        }

        // checkpoint_equivalence gate (OP_LOG.md §6): the journal must replay to
        // the same document as the snapshot path. Applies to the journal-native
        // `txns` form (the cursor is correct after history navigation) and to
        // legacy `ops` fixtures — except any that still embed the flat
        // snapshot/undo/redo history ops, whose open-then-undone transactions
        // the reshape exists to fix (none remain after the undo-law reshape, but
        // the guard stays).
        let gate_applies = if tc.get("txns").is_some() {
            true
        } else {
            !tc["ops"].as_array().unwrap().iter().any(|o| {
                matches!(o["op"].as_str(), Some("snapshot") | Some("undo") | Some("redo"))
            })
        };
        if gate_applies {
            let setup = tc["setup_svg"].as_str().unwrap();
            let replayed = replay_journal(setup, model.journal(), model.journal_head());
            if replayed != actual {
                eprintln!("=== checkpoint_equivalence GATE FAILED ({}) ===", name);
                eprintln!("--- snapshot path ---\n{}", actual);
                eprintln!("--- journal replay ---\n{}", replayed);
                panic!(
                    "checkpoint_equivalence gate failed for '{}': \
                     journal replay != snapshot path",
                    name
                );
            }
        }
    }

    /// Every `operations/` fixture that drives a golden, DERIVED from disk.
    ///
    /// This used to be a hand-typed list inline in `generate_operation_expected`,
    /// and on 2026-08-01 it carried **33 names against a corpus of 36**. The three
    /// it had silently stopped covering — `boolean_ops.json`,
    /// `paste_clipboard_text.json`, `paste_stacking.json` — were reachable by NO
    /// generator at all, so their goldens could not be regenerated by any means.
    /// Two of the three surfaced only because the R3 precision change reddened
    /// them and a complete regeneration left them red.
    ///
    /// The sibling corpora do not have this hazard because they share ONE list
    /// between the corpus test and its generator (`GESTURE_FIXTURES` is read at
    /// both sites, likewise `ACTION_FIXTURES`), so the two cannot drift from each
    /// other. The operations corpus has no such list: its cases are 36 separately
    /// named `#[test]` functions calling `run_operation_fixture` directly, which
    /// is right for granular failure reporting and left the generator enumerating
    /// the same corpus a second time, by hand. Two independent enumerations of one
    /// set is the drift.
    ///
    /// Deriving from disk removes the class rather than re-syncing the instance:
    /// a fixture added tomorrow is covered without anyone remembering. Verified at
    /// the time of the change that the derived set is EXACTLY the set the tests
    /// consume — 36 each, zero symmetric difference.
    fn operation_fixtures() -> Vec<String> {
        let dir = format!("{}/operations", FIXTURES);
        let entries = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("cannot read {}: {}", dir, e));

        let mut out = Vec::new();
        for entry in entries {
            let name = entry.expect("unreadable dir entry").file_name()
                .to_string_lossy().into_owned();
            if !name.ends_with(".json") || name.ends_with("_expected.json") {
                continue;
            }
            // A fixture drives a golden iff its cases name one.
            if read_fixture(&format!("operations/{}", name)).contains("\"expected_json\"") {
                out.push(format!("operations/{}", name));
            }
        }
        out.sort();

        // FAIL CLOSED. A derived list that silently derives to EMPTY is worse
        // than the hand-typed one it replaced: every generator run would write
        // nothing, report success, and leave every golden stale. The scan
        // breaking must red, not pass.
        assert!(
            !out.is_empty(),
            "derived ZERO operation fixtures from {} -- the scan is broken, or the \
             corpus moved. Regenerating in this state would silently write nothing \
             while reporting success.",
            dir
        );
        out
    }

    /// A3b slice 2: what one corpus case does, as an agent would observe it —
    /// the document it leaves (canonical test JSON) and each op's result class
    /// (`Ok` or the error class name, the S3 cross-language contract). It calls
    /// `op_apply` directly, NOT `apply_op`: the harness shim asserts
    /// `expected_error`, and a case whose argument was dropped is supposed to be
    /// allowed to behave differently.
    fn op_case_observation(tc: &serde_json::Value) -> (String, Vec<String>) {
        let mut model = Model::new(setup_document(tc), None);
        let mut results = Vec::new();
        let mut run = |model: &mut Model, op: &serde_json::Value| {
            results.push(match crate::document::op_apply::op_apply(model, op) {
                Ok(()) => "Ok".to_string(),
                Err(e) => e.class_name().to_string(),
            });
        };
        if let Some(txns) = tc.get("txns").and_then(|v| v.as_array()) {
            for txn in txns {
                model.begin_txn();
                for op in txn["ops"].as_array().unwrap() {
                    run(&mut model, op);
                }
                model.commit_txn();
            }
        } else {
            model.begin_txn();
            for op in tc["ops"].as_array().unwrap() {
                run(&mut model, op);
            }
            model.commit_txn();
        }
        (<DocumentOps as OpWorld>::to_test_json(&model), results)
    }

    /// Keys the corpus puts on an op for the HARNESS, not for `op_apply`. They
    /// are excluded from the derivation and must stay inert: if dropping one
    /// ever changes what `op_apply` does, it is an argument and this list is
    /// wrong.
    const OP_HARNESS_KEYS: &[&str] = &["expected_error"];

    /// A3b slice 2, each op's ARGUMENTS, DERIVED by running the corpus: for
    /// every op instance in every operations fixture, drop each key in turn and
    /// re-run the case. A key whose drop changes the observation even once is
    /// `witnessed`; a key the corpus carries whose drop never changed anything
    /// is `inert` (an argument whose corpus value equals its default reads this
    /// way, as does a key `op_apply` never reads — the corpus cannot tell them
    /// apart, and the file says so). Returns the file's canonical JSON text.
    fn derive_op_arguments() -> String {
        use std::collections::{BTreeMap, BTreeSet};
        let vocab: serde_json::Value =
            serde_json::from_str(&read_fixture("operations/op_vocabulary.json")).unwrap();
        let verbs: BTreeSet<String> = vocab["verbs"].as_object().unwrap().keys().cloned().collect();
        let mut args: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
        let mut harness: BTreeMap<String, bool> = BTreeMap::new();
        let mut types: BTreeMap<String, BTreeMap<String, BTreeSet<&'static str>>> = BTreeMap::new();
        let (mut cases, mut instances) = (0usize, 0usize);
        for fixture in operation_fixtures() {
            let tests: serde_json::Value = serde_json::from_str(&read_fixture(&fixture)).unwrap();
            for tc in tests.as_array().unwrap() {
                cases += 1;
                let base = op_case_observation(tc);
                let mut locs: Vec<serde_json::Value> = Vec::new();
                if let Some(txns) = tc.get("txns").and_then(|v| v.as_array()) {
                    for (ti, txn) in txns.iter().enumerate() {
                        for oi in 0..txn["ops"].as_array().unwrap().len() {
                            locs.push(serde_json::json!(["txns", ti, "ops", oi]));
                        }
                    }
                } else {
                    for oi in 0..tc["ops"].as_array().unwrap().len() {
                        locs.push(serde_json::json!(["ops", oi]));
                    }
                }
                for loc in locs {
                    let ptr: String = loc.as_array().unwrap().iter()
                        .map(|s| format!("/{}", s.as_str().map(str::to_string).unwrap_or_else(|| s.to_string())))
                        .collect();
                    let op = tc.pointer(&ptr).unwrap();
                    let Some(verb) = op["op"].as_str() else { continue };
                    if !verbs.contains(verb) {
                        continue; // history ops in a flat `ops` list carry no arguments
                    }
                    instances += 1;
                    let entry = args.entry(verb.to_string()).or_default();
                    // Types come only from ops the corpus expects to SUCCEED: an op
                    // carrying a harness key (`expected_error`) feeds a value in order
                    // to be refused, and a schema must not advertise it.
                    let expects_success = !OP_HARNESS_KEYS.iter().any(|h| op.get(*h).is_some());
                    let verb_types = types.entry(verb.to_string()).or_default();
                    for (k, val) in op.as_object().unwrap().iter().filter(|(k, _)| *k != "op") {
                        if expects_success && !OP_HARNESS_KEYS.contains(&k.as_str()) {
                            verb_types.entry(k.clone()).or_default().insert(json_type_name(val));
                        }
                        let mut m = tc.clone();
                        m.pointer_mut(&ptr).unwrap().as_object_mut().unwrap().remove(k);
                        let changed = op_case_observation(&m) != base;
                        let slot = if OP_HARNESS_KEYS.contains(&k.as_str()) {
                            harness.entry(format!("{verb}.{k}")).or_insert(false)
                        } else {
                            entry.entry(k.clone()).or_insert(false)
                        };
                        *slot |= changed;
                    }
                }
            }
        }
        // FAIL CLOSED: an empty derivation would write an empty file and agree with it.
        assert!(cases >= 100 && instances >= 300 && args.len() >= 40,
            "op-argument derivation read {cases} case(s), {instances} op instance(s), {} verb(s): \
             below the floor, so the scan is broken or the corpus moved", args.len());
        let live: Vec<&String> = harness.iter().filter(|(_, c)| **c).map(|(k, _)| k).collect();
        assert!(live.is_empty(), "a HARNESS key changed what op_apply does, so it is an argument: {live:?}");
        let unwitnessed: Vec<&String> = verbs.iter().filter(|v| !args.contains_key(*v)).collect();
        let arguments: serde_json::Map<String, serde_json::Value> = args.iter().map(|(v, ks)| {
            let m: serde_json::Map<String, serde_json::Value> = ks.iter()
                .map(|(k, c)| (k.clone(), serde_json::json!(if *c { "witnessed" } else { "inert" })))
                .collect();
            (v.clone(), serde_json::Value::Object(m))
        }).collect();
        let doc = serde_json::json!({
            "_doc": OP_ARGUMENTS_DOC,
            "harness_keys": OP_HARNESS_KEYS,
            "arguments": arguments,
            "argument_types": types,
            "verbs_with_no_corpus_instance": unwitnessed,
        });
        serde_json::to_string_pretty(&doc).unwrap() + "\n"
    }

    /// The JSON Schema type name of a corpus value (an integer and a float are
    /// both `number`: the ports read every numeric argument as a float).
    fn json_type_name(v: &serde_json::Value) -> &'static str {
        match v {
            serde_json::Value::Null => "null",
            serde_json::Value::Bool(_) => "boolean",
            serde_json::Value::Number(_) => "number",
            serde_json::Value::String(_) => "string",
            serde_json::Value::Array(_) => "array",
            serde_json::Value::Object(_) => "object",
        }
    }

    const OP_ARGUMENTS_DOC: &[&str] = &[
        "THE OP ARGUMENTS -- each op's argument keys, DERIVED by running the operations corpus (node A3b slice 2,",
        "docs/AGENT_API.md section 4). GENERATED: never edit by hand; regenerate with",
        "`cargo test generate_op_arguments -- --ignored` from jas_dioxus/.",
        "",
        "HOW. For every op instance in every operations fixture, each key is dropped in turn and the case re-run through",
        "`op_apply`; the observation is the document left behind and each op's result class. `witnessed`: dropping the key",
        "changed the observation at least once. `inert`: the corpus carries the key and no drop changed anything.",
        "",
        "WHAT `inert` DOES NOT MEAN. It does not mean `op_apply` ignores the key: an argument whose corpus value equals its",
        "default reads `inert` too. The corpus cannot tell those apart, so this file does not claim to.",
        "",
        "WHAT IS ASSERTED. Rust and Swift each re-derive this file from the same corpus and must match it -- Rust byte",
        "for byte (jas_dioxus/src/cross_language_test.rs `op_arguments_file_matches_the_corpus`), Swift structurally,",
        "verb by verb and key by key (JasSwift/Tests/CrossLanguageTests.swift `opArgumentsFileMatchesTheCorpus`) -- so",
        "the two ports agree on every witnessed argument.",
        "`harness_keys` are corpus keys for the test harness, excluded here and asserted inert in every verb.",
        "",
        "`argument_types`: the JSON Schema type names of the values the corpus gives each key, read ONLY from ops the",
        "corpus expects to succeed (no harness key), so a value fed in order to be refused is not advertised. They are",
        "OBSERVED types, not a contract: a key the corpus always gives as a number may accept a string. A key that",
        "appears only in error cases has no type entry.",
        "",
        "WHAT IT DOES NOT COVER. An argument the corpus never carries is absent. The verbs listed under",
        "`verbs_with_no_corpus_instance` have no entry at all.",
    ];

    /// The derived argument table equals the committed file. Not ignored.
    #[test]
    fn op_arguments_file_matches_the_corpus() {
        let derived = derive_op_arguments();
        let committed = read_fixture("operations/op_arguments.json");
        assert!(derived == committed,
            "operations/op_arguments.json is not what the corpus derives. If an op's arguments or the \
             corpus changed on purpose, regenerate it (`cargo test generate_op_arguments -- --ignored`) \
             and read the diff: a key moving from `witnessed` to `inert` means a test stopped exercising it.");
    }

    /// Regenerates `operations/op_arguments.json` from the corpus.
    #[test]
    #[ignore]
    fn generate_op_arguments() {
        let path = format!("{}/operations/op_arguments.json", FIXTURES);
        std::fs::write(&path, derive_op_arguments()).unwrap();
        eprintln!("generate_op_arguments: wrote {path}");
    }

    /// Bootstrap helper: generate expected JSON for operation tests.
    /// Run with: cargo test generate_operation_expected -- --nocapture --ignored
    ///
    /// Covers whatever `operation_fixtures()` finds on disk — see the note there
    /// for why this is derived rather than listed.
    #[test]
    #[ignore]
    fn generate_operation_expected() {
        let fixtures = operation_fixtures();
        // State the scope where the work is reported: a reader must be able to
        // tell from the output alone how much of the corpus this run covered.
        eprintln!(
            "generate_operation_expected: {} fixture(s) derived from {}/operations",
            fixtures.len(),
            FIXTURES
        );
        for fixture in &fixtures {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

            for tc in tests.as_array().unwrap() {
                let name = tc["name"].as_str().unwrap();
                let expected_file = tc["expected_json"].as_str().unwrap();
                let actual = run_operation_test(tc);
                let path = format!("{}/operations/{}", FIXTURES, expected_file);
                std::fs::write(&path, &actual)
                    .unwrap_or_else(|e| panic!("Failed to write {}: {}", path, e));
                eprintln!("Generated: {} -> {}", name, expected_file);
            }
        }
    }

    /// The corpus and its generator must enumerate the SAME set.
    ///
    /// Not ignored, so it runs in CI. The hand-typed list this replaced drifted
    /// to 33 against a corpus of 36 and nothing noticed for as long as it took an
    /// unrelated precision change to red two of the three orphans. This pins the
    /// property that made the drift possible: every fixture the corpus consumes
    /// must be one the generator can regenerate.
    #[test]
    fn every_operation_fixture_the_corpus_consumes_is_regenerable() {
        let derived: std::collections::BTreeSet<String> =
            operation_fixtures().into_iter().collect();

        // The corpus side, read from the test source rather than a second list —
        // a third enumeration would reintroduce exactly the drift being fixed.
        let src = include_str!("cross_language_test.rs");
        let mut consumed = std::collections::BTreeSet::new();
        const CALL: &str = "run_operation_fixture(\"";
        for (idx, _) in src.match_indices(CALL) {
            let arg = &src[idx + CALL.len()..];
            if let Some(end) = arg.find('"') {
                consumed.insert(arg[..end].to_string());
            }
        }

        assert!(
            !consumed.is_empty(),
            "scanned ZERO run_operation_fixture call sites -- the scan is broken \
             and this assertion would pass vacuously"
        );

        let unregenerable: Vec<_> = consumed.difference(&derived).collect();
        assert!(
            unregenerable.is_empty(),
            "{} fixture(s) are consumed by the corpus but reachable by no \
             generator, so their goldens cannot be regenerated by any means: {:?}",
            unregenerable.len(),
            unregenerable
        );
    }

    // ===============================================================
    // GESTURE equivalence corpus (mirrors the OPERATION corpus above,
    // but drives the CanvasTool seam — raw pointer events through a
    // YamlTool — instead of op_apply). A gesture fixture replays a
    // sequence of pointer events against a tool built from the
    // workspace spec and serializes the resulting document.
    //
    // Identity-view convention: the model is loaded with the default
    // (identity) view, so the event x/y ARE document coordinates
    // (pointer_event_payload computes doc_x == x when zoom == 1 and
    // view_offset == 0). shift/alt default to false; `dragging`
    // defaults to false on move events.
    //
    // Self-bracketing: each tool that mutates the document does its
    // own `doc.snapshot` (see e.g. rect.yaml's on_mouseup), so the
    // gesture runner does NOT wrap events in begin_txn/commit_txn —
    // unlike the operation runner, which owns the transaction bracket.
    // ===============================================================

    /// The list of gesture fixture files under `test_fixtures/gestures/`.
    /// Inc-1 seeded the rectangle-draw gesture; inc-2 adds the remaining
    /// press-drag-release draw tools (line / ellipse / rounded_rect /
    /// polygon / star).
    const GESTURE_FIXTURES: &[&str] = &[
        "draw_rect.json",
        // INVISIBLE (2026-10-17): every hit walker skips a hidden path, set up
        // through `setup_test_json` because SVG cannot carry a hidden element.
        "hidden_paths_are_not_hit.json",
        // VIEWSEED: the same Rect drag at a NON-identity view (zoom 2, offset
        // (-100, -50)). Every other gesture vector runs at the identity view,
        // where the screen→doc conversion in pointer_event_payload is
        // algebraically the identity and a tool that skipped it would still
        // pass. See CORPUS_CENSUS.md §5.7.
        "draw_rect_zoomed.json",
        "draw_line.json",
        "draw_ellipse.json",
        "draw_ellipse_shift.json",
        "draw_rect_shift.json",
        // SHIFTZOOM: the same two Shift drags at zoom 1.5, where the
        // doc-space anchor is NOT dyadic. The pair above runs at zoom 1,
        // where every anchor is an exact integer and a commit that
        // RECOVERS the constrained side by re-subtracting the anchor
        // happens to be exact — which is why SHIFTCONSTRAIN shipped a
        // Shift that only drew a true circle/square at 100% zoom. Both
        // cases carry `expected_exact`, since the 4-dp canonical golden
        // cannot see the one-ulp gap between rx and ry.
        "draw_ellipse_shift_zoomed.json",
        "draw_on_a_locked_or_hidden_layer.json",
        "draw_rect_shift_zoomed.json",
        "draw_rounded_rect.json",
        "brush_options.json",
        "distances_on_the_screen.json",
        "transforms_where_the_artwork_is_seen.json",
        "draw_where_the_pointer_is.json",
        // What Shift and Alt do in a drag, tool by tool (specification/TOOLS.md).
        "shift_holds_to_45_degrees.json",
        "alt_draws_from_the_middle.json",
        "alt_transforms_a_copy.json",
        "selection_click_and_escape.json",
        "draw_polygon.json",
        "draw_star.json",
        // First SELECTION-family gesture (TESTING_STRATEGY.md §5 rec 4):
        // a click-select. Unlike the draw tools, the selection tool's
        // on_mousedown HIT-TESTS — it resolves the top-most element whose
        // bounds contain the press point (doc-space, headless, deterministic
        // via doc_primitives::hit_test) and sets the selection from it. The
        // press point (36,36) is dead-center of the first rect in
        // two_rects.svg (doc-bounds 0..72 in both axes after the 0.75 px->pt
        // import scale), unambiguously inside its bounds and 36 units clear of
        // the second rect (which starts at doc-x 72). No geometry changes; only
        // the selection becomes [{kind:"all", path:[0,0]}].
        "select_click.json",
        // D4 (SCOPE-effective-locked.md §3): the same click-select, but on a
        // document whose LAYERS overlap. Every other selection-family vector
        // is single-layer, where a forward and a reversed layer walk are the
        // same walk — so the corpus could not see that this port's layer loop
        // in doc_primitives::hit_test/hit_test_deep was NOT reversed while
        // Swift's and the live Python reference's both were. Topmost-first is
        // what hit-testing means, so the press at doc(36,36) — inside both the
        // Background rect and the Foreground circle — must resolve [1, 0].
        "select_click_multi_layer.json",
        // F-B / O1.2c (flask's third harness run): the S-B harness's chooser
        // AIMS at the centre of the largest filled shape and then asserts
        // against the element the APP selected. That mirror was read out of the
        // reference interpreter's source and never driven against a live hit
        // test — the harness's own fixture hand-writes the app's answer, and a
        // hand-written oracle cannot disagree with the mirror it came from.
        // Here the largest filled element is FIRST in document order and a
        // group spanning the same region is LAST, so the aim ([0,0]) and the
        // answer ([0,2]) differ; every other selection vector presses where the
        // two rules agree. `prototypes/sb_winui/harness_selftest.ps1` reads this
        // vector's expected JSON, so the chooser reds here rather than on kenai.
        "select_click_topmost_over_largest_filled.json",
        // Marquee-select (TESTING_STRATEGY.md §5 rec 4): the other half of
        // the selection tool. When on_mousedown hit-tests to NULL (press on
        // empty space, here doc(-10,-10), outside both rects) the tool enters
        // MARQUEE mode, recording doc_marquee_start/end; on_mousemove updates
        // the end; on_mouseup commits via doc.select_in_rect with the
        // min/max-normalized marquee bounds. The marquee here drags to
        // doc(200,100), fully enclosing BOTH rects (doc-bounds 0..144 x
        // 0..72) — so the contain-vs-intersect semantics of select_in_rect
        // don't matter, and the result is unambiguously both elements:
        // [{kind:"all", path:[0,0]}, {kind:"all", path:[0,1]}].
        "select_marquee.json",
        "select_marquee_in_scaled_group.json",
        // Blob Brush paint with an app-level fill precondition (the
        // hollow-blob regression gate). The case sets `app_state`:
        // {fill_color:#ff0000, blob_brush_size:10}, which the runner
        // routes through the production CanvasTool::sync_global_state
        // bridge before the gesture — exactly as the canvas does. The
        // committed Path MUST carry fill=red; before the bridge existed
        // the blob committed fill=null (hollow). Pins the white/null fill
        // contract cross-language. See BLOB_BRUSH_TOOL.md.
        "blob_paint_fill.json",
        // Paintbrush paint with app-level options (the paintbrush_*
        // disconnect gate). app_state sets paintbrush_fidelity:3 (=>
        // fit_error 5.0, a SMOOTHED fit) + paintbrush_fill_new_strokes:true
        // + fill_color, routed through sync_global_state. The committed
        // Path must be filled blue AND smoothed; before the paintbrush_*
        // keys were bridged the live tool used fit_error=0 (no smoothing)
        // and dropped the fill. See PAINTBRUSH_TOOL.md.
        "paintbrush_paint_fill.json",
        "paintbrush_edit_in_scaled_group.json",
        // An edit of one piece of a path of several, and from a path's first point (row 837).
        "paintbrush_edit_pieces.json",
        "recorded_rect.json",
        "recorded_rect_panzoom.json",
        "recorded_blob_dot.json",
        "recorded_blob_merge.json",
        "recorded_blob_separate.json",
        // TRANSFORM-BLIND MERGE gate (S-3). The setup's only element is a
        // blob-brush path whose LOCAL `d` is the square 0..72 (doc units) and
        // whose `common.transform` is translate(300,300) — so it RENDERS at
        // doc 300..372. The sweep runs at doc y=50 from x=50 to x=150, i.e.
        // the painted region is x 45..155 / y 45..55, which does not come
        // within 145 units of where that blob is drawn. The correct document
        // therefore has TWO children: the existing blob untouched, plus a new
        // blob at the painted location.
        //
        // What the transform-blind code produced: the match test ran
        // `path_to_polygon_set(&pe.d)` on the RAW `d` (0..72), which DOES
        // overlap the sweep, so the two merged into ONE child whose `d` was
        // the doc-space union pushed back through no matrix at all — one
        // child, and the new ink drawn offset by the matrix's (300, 300) from
        // where the artist put it. See transcripts/BLOB_BRUSH_TOOL.md
        // §Transform.
        "blob_transform_no_merge.json",
        // The POSITIVE half of the pair above. The setup is the same square
        // 0..72 with the transform removed, so it sits exactly under the sweep
        // and the merge is CORRECT: one child, the union, at doc x 0..155.
        //
        // Also a gate on `jas:tool-origin` surviving an SVG IMPORT.
        // `tool_origin` is not a key of the canonical test JSON, so no
        // serialization gate observes it directly; only a merge depends on it.
        // Counted mechanically: `grep -rl "jas:tool-origin" test_fixtures/svg`
        // returns three files, all added with these fixtures, and the two that
        // MERGE (this one and blob_transform_merge) are the ones whose goldens
        // change if the tag is dropped — blob_transform_no_merge yields two
        // children either way. This is the fixture that caught it.
        //
        // It is also the identity-transform guard on the transform work: a
        // matrix-aware merge must leave a transform-less element's result
        // byte-identical to what it was before.
        "blob_import_merge.json",
        // The n == 1 arm WITH a matrix — the only gate whose merged `d` is
        // written THROUGH a matrix, so the only one the inverse write-back can
        // be seen through (mutation-proved: dropping the inverse fails
        // gesture_corpus on this vector and nothing else). Same setup as
        // blob_transform_no_merge (local square 0..72, translate(300,300), so
        // drawn at doc 300..372); this sweep runs at doc y=336 from x=320 to
        // x=420, which DOES cross it. One child results, keeping the source's
        // id and its matrix, and `d` must come back in the source's LOCAL
        // space: the square unioned with the sweep mapped through the inverse,
        // spanning local x 0..125, y 0..72.
        //
        // Without the inverse the union is written in document coordinates and
        // the whole element is then drawn through translate(300,300) on top of
        // that — offset by (300, 300) from where it belongs — while every
        // field-list test (`assert_only_d_changed`) still passes: they graft
        // the source's `d` onto the output and never look at it.
        "blob_transform_merge.json",
        // Strokes that bend: a loop over a moved blob with a slanted tip, one
        // alone, and the eraser along a wave. Their outlines are curves.
        "blob_keeps_its_curves.json",
        // YAML coverage census, NOT_YET_BUILT tools (2026-10-10): the first
        // gesture case for five tools that need no prior selection.
        "pencil_drag.json",
        "paint_in_hand.json",
        "lasso_around_rect.json",
        "magic_wand_click.json",
        "partial_selection_marquee_corner.json",
        "partial_selection_press.json",
        "one_drag_one_step.json",
        "drags_that_end.json",
        // Row 587: the curves S, T and A stand for, where they are drawn.
        "click_on_a_bend.json",
        "partial_selection_marquee_in_scaled_group.json",
        "partial_selection_drag_corner_anchor.json",
        // The control-point probe hits a corner WHERE IT IS DRAWN, through its
        // group's transform (2026-10-16): a rect (0,0,30,30 pt) in a group
        // scaled 2x and translated (60,30) pt draws its corner 2 at (120,90).
        // The press there grabs it and the (10,10) drag lands as (5,5) in
        // the rect's own space. Before the fix the press missed and the drag
        // was a marquee that changed nothing.
        "partial_selection_drag_corner_in_scaled_group.json",
        "artboard_drag.json",
        "artboard_tool.json",
        "gradient_tool.json",
        // YAML coverage census, NOT_YET_BUILT tools (2026-10-12): the first
        // gesture case for the last twelve tools. Most act on a selection, which
        // the case seeds (`selection`); Hand and Zoom pin `expected_view`.
        "rotate_drag_quarter.json",
        "scale_drag_double.json",
        "shear_drag_along_diagonal.json",
        "eyedropper_click_copies_to_selection.json",
        "eyedropper_click_copies_to_a_wrapped_shape.json",
        "eyedropper_click_in_a_group.json",
        "eyedropper_locked_and_hidden.json",
        "pen_closed_triangle.json",
        "add_anchor_point_on_line.json",
        "add_anchor_point_in_scaled_group.json",
        "delete_anchor_point_corner.json",
        "delete_anchor_point_in_scaled_group.json",
        "anchor_point_drag_corner_to_smooth.json",
        "anchor_point_drag_corner_to_smooth_in_scaled_group.json",
        "anchor_point_press_smooth_collapses.json",
        "anchor_point_shows_as_it_goes.json",
        "pen_holds_what_was_placed.json",
        "arrow_keys_change_the_points.json",
        "magic_wand_gradients.json",
        "paintbrush_edit_over_the_start.json",
        "smooth_zigzag.json",
        "smooth_zigzag_in_scaled_group.json",
        // A path of several pieces, each refitted by itself (row 837).
        "smooth_pieces.json",
        "path_eraser_cuts_line.json",
        "path_eraser_cuts_transformed_line.json",
        "path_eraser_cuts_line_in_scaled_group.json",
        "path_eraser_cuts_radial_path.json",
        // Closed paths, paths of several pieces, and one move over two sides (row 832).
        "path_eraser_pieces.json",
        "in_an_inner_layer.json",
        "hand_drag_pans.json",
        "zoom_click_zooms_in.json",
    ];

    #[cfg(feature = "web")]
    /// Run a gesture fixture and return the resulting Model. Resolves
    /// the fixture's `setup_svg` file reference, then delegates to the
    /// SHARED corpus replay path (`recorder::replay::run_gesture_case`)
    /// — the same code the recorder's record-stop fidelity check and
    /// the `corpus_replay` bin run, so corpus replay and recording
    /// verification can never drift apart.
    fn run_gesture_model(tc: &serde_json::Value) -> Model {
        // `setup_test_json` is the door for a setup SVG cannot carry (a hidden
        // element), as the operations corpus's `setup_document` is.
        if let Some(name) = tc.get("setup_test_json").and_then(|v| v.as_str()) {
            let doc = test_json_to_document(&read_fixture(&format!("expected/{name}")));
            return crate::recorder::replay::run_gesture_case_on(tc, doc);
        }
        let setup_svg = read_fixture(&format!("svg/{}", tc["setup_svg"].as_str().unwrap()));
        crate::recorder::replay::run_gesture_case(tc, &setup_svg)
    }

    #[cfg(feature = "web")]
    fn run_gesture_test(tc: &serde_json::Value) -> String {
        document_to_test_json(run_gesture_model(tc).document())
    }

    #[cfg(feature = "web")]
    /// Full-precision value of one named geometry field, for the
    /// `expected_exact` assertion below. Deliberately a short, explicit
    /// table rather than a reflective lookup: a fixture naming a field
    /// this list does not carry is a fixture bug, and saying so loudly
    /// beats silently asserting nothing.
    fn gesture_exact_field(el: &crate::geometry::element::Element, field: &str) -> f64 {
        use crate::geometry::element::Element;
        match (el, field) {
            (Element::Ellipse(e), "cx") => e.cx,
            (Element::Ellipse(e), "cy") => e.cy,
            (Element::Ellipse(e), "rx") => e.rx,
            (Element::Ellipse(e), "ry") => e.ry,
            (Element::Rect(r), "x") => r.x,
            (Element::Rect(r), "y") => r.y,
            (Element::Rect(r), "width") => r.width,
            (Element::Rect(r), "height") => r.height,
            _ => panic!("expected_exact: field {field:?} is not readable on {el:?}"),
        }
    }

    #[cfg(feature = "web")]
    /// OPTIONAL second assertion: `expected_exact`.
    ///
    /// The canonical document JSON rounds every float to 4 decimal
    /// places, which is right for a cross-language golden but blind to a
    /// one-ulp defect. Shift-constrained drawing is exactly that kind of
    /// contract — a circle is a circle only if rx and ry are the SAME
    /// double, and at a non-dyadic zoom a commit that re-derives the
    /// radius from a coordinate misses by ~1e-14, which the golden
    /// cannot show. This block names an element by path and pins chosen
    /// fields at FULL precision.
    ///
    /// The comparison is EXACT (`==` on f64), on the same reasoning as
    /// `assert_action_view`: both ports run the same IEEE-754 double
    /// operations on the same inputs and the fixture literals are
    /// shortest-round-trip forms, so any difference is a real
    /// divergence, not a formatting artifact. Cases without the block
    /// are unaffected. Mirrors Swift `assertGestureExact`.
    fn assert_gesture_exact(tc: &serde_json::Value, doc: &crate::document::document::Document) {
        let Some(exact) = tc.get("expected_exact") else { return };
        let name = tc["name"].as_str().unwrap();
        let path: Vec<usize> = exact["path"]
            .as_array()
            .expect("expected_exact.path must be an array")
            .iter()
            .map(|v| v.as_u64().expect("expected_exact.path entries must be integers") as usize)
            .collect();
        let el = doc
            .get_element(&path)
            .unwrap_or_else(|| panic!("expected_exact: '{name}' has no element at path {path:?}"));
        let fields = exact["fields"]
            .as_object()
            .expect("expected_exact.fields must be an object");
        for (field, want) in fields {
            let want = want.as_f64().expect("expected_exact field values must be numbers");
            let got = gesture_exact_field(el, field);
            assert!(
                got == want,
                "Gesture test '{name}': element {path:?} field {field} is {got:?}, \
                 expected EXACTLY {want:?} (delta {:e})",
                got - want
            );
        }
    }

    #[cfg(feature = "web")]
    /// Mirror of `assert_operation_test`: replay the gesture and compare
    /// the canonical document JSON against the pinned golden, dumping
    /// EXPECTED/ACTUAL on mismatch. Then apply the case's optional
    /// full-precision `expected_exact` pins.
    fn assert_gesture_test(tc: &serde_json::Value) {
        let name = tc["name"].as_str().unwrap();
        let expected_file = tc["expected_json"].as_str().unwrap();
        let expected = read_fixture(&format!("gestures/{}", expected_file));
        let expected = expected.trim();
        let model = run_gesture_model(tc);
        // A drag keeps the document it started from to go back to. Kept past
        // the gesture, the next dialog to close goes back to it, and the work
        // done since is lost.
        assert!(!model.has_preview_snapshot(), "{name}: the gesture is over and still keeps its first document");
        let actual = document_to_test_json(model.document());

        if actual != expected {
            eprintln!("=== EXPECTED ({}) ===", name);
            eprintln!("{}", expected);
            eprintln!("=== ACTUAL ({}) ===", name);
            eprintln!("{}", actual);
            panic!("Gesture test '{}' failed: canonical JSON mismatch", name);
        }

        assert_gesture_exact(tc, model.document());
        assert_view_triple(tc, &model);
        // `expected_can_undo`: whether the gesture left an undo step (row
        // 241). Swift's gesture runner reads the same key.
        if let Some(want) = tc.get("expected_can_undo") {
            let want = want.as_bool().unwrap_or_else(|| {
                panic!("Gesture test '{name}': expected_can_undo is not a bool: {want}")
            });
            assert_eq!(model.can_undo(), want,
                "Gesture test '{name}': can_undo is {} but the corpus pins {want}", model.can_undo());
        }
        // `expected_undo_steps`: how many undo steps the gesture left, and that
        // undoing them all gives back the artwork it started from (row 526).
        if let Some(want) = tc.get("expected_undo_steps") {
            let want = want.as_u64().unwrap_or_else(|| {
                panic!("Gesture test '{name}': expected_undo_steps is not a count: {want}")
            });
            let (mut model, start) = (model, gesture_start(tc));
            assert_eq!(drain_undo(&mut model), want, "Gesture test '{name}': undo steps");
            assert_eq!(artwork(&model), start, "Gesture test '{name}': every step undone");
        }
    }

    #[cfg(feature = "web")]
    /// The document without its selection: what an undo step is about.
    fn artwork(model: &Model) -> serde_json::Value {
        let mut v: serde_json::Value = serde_json::from_str(&document_to_test_json(model.document())).unwrap();
        v["selection"] = serde_json::Value::Null;
        v
    }

    #[cfg(feature = "web")]
    /// The artwork a gesture case starts from.
    fn gesture_start(tc: &serde_json::Value) -> serde_json::Value {
        let mut tc = tc.clone();
        tc["events"] = serde_json::json!([]);
        artwork(&run_gesture_model(&tc))
    }

    #[cfg(feature = "web")]
    /// Undo until nothing is left; how many steps there were.
    fn drain_undo(model: &mut Model) -> u64 {
        let mut steps = 0;
        while model.can_undo() {
            model.undo();
            steps += 1;
        }
        steps
    }

    #[cfg(feature = "web")]
    /// A case's events as a mouse delivers them: each dragging move in four
    /// frames. The corpus writes most drags as one move, which cannot show a
    /// step per frame (row 526).
    fn in_frames(events: &[serde_json::Value]) -> Vec<serde_json::Value> {
        let mut out: Vec<serde_json::Value> = Vec::new();
        for e in events {
            if let (Some(prev), true) = (out.last().cloned(), e["kind"] == "move" && e["dragging"] == true) {
                let at = |v: &serde_json::Value, k: &str| v[k].as_f64().unwrap();
                for k in 1..4 {
                    let mut frame = e.clone();
                    for axis in ["x", "y"] {
                        frame[axis] = serde_json::json!(at(&prev, axis) + (at(e, axis) - at(&prev, axis)) * k as f64 / 4.0);
                    }
                    out.push(frame);
                }
            }
            out.push(e.clone());
        }
        out
    }

    /// Row 633: cutting a path carrying a radial gradient keeps its colours in
    /// place — judged directly by the printed picture before the cut, away from
    /// the eraser's bite. Runs natively (no `web` gate) via `path_erase_at_rect`;
    /// the full gesture-runner replay is also pinned in `gesture_corpus`.
    /// Swift twin: `pathEraserRadialKeepsPictureBeforeCut`.
    #[test]
    fn path_eraser_radial_keeps_picture_before_cut() {
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(&read_fixture("gestures/path_eraser_cuts_radial_path.json")).unwrap();
        let tc = &cases[0];
        let with_board = |mut doc: crate::document::document::Document| {
            let mut board = crate::document::artboard::Artboard::default_with_id("a".into());
            (board.x, board.y, board.width, board.height) = (0.0, 0.0, 204.0, 140.0);
            doc.artboards = vec![board];
            doc
        };
        let setup_doc = test_json_to_document(&read_fixture(&format!(
            "expected/{}", tc["setup_test_json"].as_str().unwrap()
        )));
        let before_doc = with_board(setup_doc.clone());
        let mut after_model = Model::new(setup_doc, None);
        let evs = tc["events"].as_array().unwrap();
        let x0 = evs[0]["x"].as_f64().unwrap();
        let y0 = evs[0]["y"].as_f64().unwrap();
        let x1 = evs[1]["x"].as_f64().unwrap();
        let y1 = evs[1]["y"].as_f64().unwrap();
        crate::interpreter::effects::path_erase_at_rect(&mut after_model, x0, y0, x1, y1, 2.0);
        assert_eq!(
            after_model.document().layers[0].children().map_or(0, |c| c.len()), 2,
            "the eraser must sever the radial V-path into two fragments"
        );
        let after_doc = with_board(after_model.document().clone());
        let (Some((w, before)), Some((w2, after))) = (printed_page(&before_doc), printed_page(&after_doc)) else {
            return;
        };
        assert_eq!(w, w2);
        // Compare every pixel strictly above y = 82 (at least 18 pt above the cut
        // caps at y = 100): both legs have identical geometry there, so every
        // radial colour must match the picture before the cut.
        let mut inked = 0usize;
        let mut off = 0usize;
        for y in 0..82usize {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let a = &before[i..i + 3];
                let b = &after[i..i + 3];
                if a.iter().any(|&v| v < 250) || b.iter().any(|&v| v < 250) {
                    inked += 1;
                }
                if a.iter().zip(b).any(|(&p, &q)| (p as i32 - q as i32).abs() > 4) {
                    off += 1;
                }
            }
        }
        assert!(inked > 500, "expected >500 inked pixels on the upper legs, got {inked}");
        assert_eq!(off, 0, "cut radial fragments differ from picture before cut: {off} pixels differ of {inked} inked");
    }

    #[cfg(feature = "web")]
    /// ONE DRAG, ONE UNDO STEP, over every drag of the gesture corpus, each in
    /// the frames a mouse delivers (row 526; workspace/tools/README.md, "A
    /// pointer gesture is one transaction"). One Undo gives back the artwork;
    /// so does Escape before the release, and so does choosing another tool,
    /// and those two leave no step. The Smooth tool keeps its work on both
    /// (SMOOTH_TOOL.md), as one step. Swift: `gestureCorpusOneDragIsOneUndoStep`.
    #[test]
    fn gesture_corpus_one_drag_is_one_undo_step() {
        let (mut wrong, mut drags): (Vec<String>, usize) = (Vec::new(), 0);
        for fixture in GESTURE_FIXTURES {
            let tests: serde_json::Value = serde_json::from_str(&read_fixture(&format!("gestures/{fixture}"))).unwrap();
            for tc in tests.as_array().unwrap() {
                let events = tc["events"].as_array().unwrap();
                let count = |kind: &str| events.iter().filter(|e| e["kind"] == kind).count();
                let drag = events.iter().any(|e| e["kind"] == "move" && e["dragging"] == true);
                if !drag || count("key") > 0 || count("double_click") > 0 {
                    continue;
                }
                drags += 1;
                let (name, start, frames) = (tc["name"].as_str().unwrap(), gesture_start(tc), in_frames(events));
                let run = |events: Vec<serde_json::Value>| {
                    let mut tc = tc.clone();
                    tc["events"] = serde_json::Value::Array(events);
                    let mut model = run_gesture_model(&tc);
                    let end = artwork(&model);
                    (end != start, drain_undo(&mut model), artwork(&model) == start)
                };
                let (changed, steps, back) = run(frames.clone());
                let want = tc["expected_undo_steps"].as_u64().unwrap_or(u64::from(changed));
                if steps != want || !back {
                    wrong.push(format!("{name}: {steps} undo steps, not {want} (all undone gives the start: {back})"));
                }
                // A case of several strokes ends more than one gesture.
                if count("press") > 1 {
                    continue;
                }
                let keeps = tc["tool"] == "smooth";
                let (release, held) = frames.split_last().unwrap();
                for (what, key) in [("Escape", "Escape"), ("another tool", "V")] {
                    let mut events = held.to_vec();
                    events.push(serde_json::json!({"kind": "key", "key": key}));
                    events.push(release.clone());
                    let (changed, steps, back) = run(events);
                    if changed != keeps || steps != u64::from(keeps) || !back {
                        wrong.push(format!("{name}: {what} before the release: changed {changed}, {steps} undo steps"));
                    }
                }
            }
        }
        assert!(drags >= 60, "only {drags} drags read from the corpus");
        assert!(wrong.is_empty(), "{} of {drags} drags:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[cfg(feature = "web")]
    #[test]
    fn gesture_corpus() {
        for fixture in GESTURE_FIXTURES {
            let json_str = read_fixture(&format!("gestures/{}", fixture));
            let tests: serde_json::Value = serde_json::from_str(&json_str)
                .unwrap_or_else(|e| panic!("gesture fixture {} is not valid JSON: {}", fixture, e));
            for tc in tests.as_array().unwrap() {
                assert_gesture_test(tc);
            }
        }
    }

    /// THE COPY PAYLOAD (Edit > Copy, Ctrl+C): the selection's elements, in
    /// selection order, in one unnamed layer with no artboard, as SVG. Every
    /// app puts these bytes on the system clipboard, so the cases pin them
    /// byte for byte across the ports (`test_fixtures/clipboard/`). An empty
    /// selection has no payload (`expected_svg: null`).
    fn copy_payload_of(case: &serde_json::Value) -> Option<String> {
        use crate::document::document::ElementSelection;
        let mut doc = crate::geometry::svg::svg_to_document(
            &read_fixture(&format!("svg/{}", case["setup_svg"].as_str().unwrap())));
        doc.selection = case["select"].as_array().unwrap().iter()
            .map(|p| ElementSelection::all(p.as_array().unwrap().iter()
                .map(|i| i.as_u64().unwrap() as usize).collect()))
            .collect();
        crate::document::op_apply::selection_clipboard_svg(&doc)
    }

    #[test]
    fn copy_payload_corpus() {
        let cases: serde_json::Value =
            serde_json::from_str(&read_fixture("clipboard/copy_payload.json")).unwrap();
        let cases = cases.as_array().unwrap();
        assert!(cases.len() >= 7, "the copy-payload corpus lost cases: {}", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let expected = case["expected_svg"].as_str()
                .map(|f| read_fixture(&format!("clipboard/{f}")));
            assert_eq!(copy_payload_of(case), expected, "copy payload {name}");
        }
    }

    /// `paint/live_copies.json`: (name, the drawing with a live copy, the same without one).
    fn live_copy_twins() -> Vec<(String, crate::document::document::Document, crate::document::document::Document)> {
        let corpus: serde_json::Value = serde_json::from_str(&read_fixture("paint/live_copies.json")).unwrap();
        let cases = corpus["cases"].as_array().unwrap();
        assert!(cases.len() >= 27, "the live-copy corpus lost cases: {}", cases.len());
        cases.iter().map(|c| {
            let open = |body: &str| crate::geometry::svg::svg_to_document(&format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><defs>{}</defs><g>{body}</g></svg>",
                c["defs"].as_str().unwrap()));
            let (mut copy, mut twin) = (open(c["copy"].as_str().unwrap()), open(c["same_as"].as_str().unwrap()));
            if let Some(hex) = c["fill"].as_str() {
                let fill = crate::geometry::element::Fill::new(crate::geometry::element::Color::from_hex(hex).unwrap());
                let painted = crate::geometry::element::with_fill(copy.get_element(&vec![0, 0]).unwrap(), Some(fill));
                copy = copy.replace_element(&vec![0, 0], painted);
            }
            if let Some(artwork) = c["mask"].as_str() {
                let subtree = open(artwork).get_element(&vec![0, 0]).unwrap().clone();
                for doc in [&mut copy, &mut twin] {
                    let mut elem = doc.get_element(&vec![0, 0]).unwrap().clone();
                    elem.common_mut().mask = Some(Box::new(crate::geometry::element::Mask {
                        subtree: Box::new(subtree.clone()),
                        clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
                    }));
                    *doc = doc.replace_element(&vec![0, 0], elem);
                }
            }
            assert!(matches!(&*copy.layers[0].children().unwrap()[0], crate::geometry::element::Element::Live(crate::geometry::live::LiveVariant::Reference(_))),
                "{}: the reader kept no live copy, so this case tests nothing", c["name"]);
            assert!(!matches!(&*twin.layers[0].children().unwrap()[0], crate::geometry::element::Element::Live(_)), "{}: the twin holds one too", c["name"]);
            (c["name"].as_str().unwrap().to_string(), copy, twin)
        }).collect()
    }

    /// A live copy is drawn, measured, hit and printed as the same drawing
    /// without one is (SYMBOLS.md §3). Pixels: `canvas/render.rs`, in a browser.
    #[test]
    fn a_live_copy_is_what_its_original_is() {
        use crate::interpreter::doc_primitives::{hit_test, register_document};
        use crate::document::id_index::{rebuild_id_index, IndexResolver};
        let drawn = |d: &crate::document::document::Document| {
            let mut rec = crate::painter::recording::RecordingPainter::new();
            crate::document::paint::emit_document(&mut rec, d);
            format!("{:?}", rec.commands())
        };
        let mut wrong = Vec::new();
        for (name, copy, twin) in live_copy_twins() {
            let (a, b) = (drawn(&copy), drawn(&twin));
            assert!(b.len() > 60, "{name}: the twin draws nothing: {b}");
            if a != b { wrong.push(format!("{name}: drawn\n  copy {a}\n  twin {b}")); }
            let measured = |d: &crate::document::document::Document| {
                let index = rebuild_id_index(d);
                crate::geometry::element::resolved_bounds_with(&d.layers[0], &IndexResolver(&index), crate::geometry::element::Element::bounds)
            };
            let (Some(a), Some(b)) = (measured(&copy), measured(&twin)) else { wrong.push(format!("{name}: no box")); continue };
            let far = [(a.0, b.0), (a.1, b.1), (a.2, b.2), (a.3, b.3)].iter().map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
            if far > 1e-6 { wrong.push(format!("{name}: box {a:?}, twin {b:?}")); }
            let hits = |d: &crate::document::document::Document| -> Vec<(i32, i32)> {
                let _doc = register_document(d.clone());
                (0..60).flat_map(|y| (0..60).map(move |x| (4 * x + 1, 4 * y + 1)))
                    .filter(|&(x, y)| hit_test(x as f64, y as f64) != crate::interpreter::expr_types::Value::Null).collect()
            };
            let (a, b) = (hits(&copy), hits(&twin));
            assert!(b.len() > 3, "{name}: the twin is hit nowhere");
            if a != b { wrong.push(format!("{name}: hit at {} points, the twin at {}", a.len(), b.len())); }
            let printed = |d: &crate::document::document::Document| String::from_utf8_lossy(&crate::geometry::pdf::document_to_pdf(d)).into_owned();
            if printed(&copy) != printed(&twin) { wrong.push(format!("{name}: printed")); }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// The first printed page, drawn by a PDF reader at a pixel a point: its
    /// width and its colours, the top line first. None where this machine has no
    /// `pdftoppm`; CI says it must (`JAS_PRINTED_PAGES=required`).
    fn printed_page(doc: &crate::document::document::Document) -> Option<(usize, Vec<u8>)> {
        drawn_page(&crate::geometry::pdf::document_to_pdf(doc))
    }

    fn drawn_page(pdf: &[u8]) -> Option<(usize, Vec<u8>)> {
        drawn_by(&["-r", "72"], pdf)
    }

    /// The page as `pdftoppm` draws it when it is asked for `how`.
    fn drawn_by(how: &[&str], pdf: &[u8]) -> Option<(usize, Vec<u8>)> {
        let out = crate::geometry::pdf::of_a_reader("pdftoppm", &[how, &["-f", "1", "-l", "1", "-"]].concat(), pdf)?;
        // P6, width, height, 255, then three bytes a pixel.
        let mut at = 0;
        let mut word = || {
            let end = at + out[at..].iter().position(u8::is_ascii_whitespace).expect("a header");
            let w = String::from_utf8_lossy(&out[at..end]).into_owned();
            at = end + 1;
            w
        };
        assert_eq!(word(), "P6");
        let width = word().parse().unwrap();
        (word(), word());
        Some((width, out[at..].to_vec()))
    }

    /// A page holds the letters of its drawing (PRINT.md, Letters): a text in a face
    /// whose letters are boxes is printed as those boxes, each where the drawing has
    /// the letter, and can be read and searched as text.
    ///
    /// The drawing's measures are Helvetica's here, and not the face's own: at 40 an A
    /// is 26.68 wide, a B too, a space 11.12, and what Helvetica has not 22.24, and here
    /// 10 more for each. Not on Windows, which measures by a face of its own.
    #[cfg(not(all(feature = "d2d", windows)))]
    #[test]
    fn a_page_is_printed_in_its_own_letters() {
        use crate::geometry::{font_file::boxes, pdf::{document_to_pdf_in, PrintedFace}};
        use crate::painter::corpus::{apart, strays};
        let faces = |tables: std::collections::BTreeMap<[u8; 4], Vec<u8>>, thicker: f64, slant: f64| -> crate::geometry::pdf::Faces {
            let file = std::rc::Rc::new(boxes::font(&tables).expect("a font"));
            std::rc::Rc::new(move |font: &str| {
                if font.ends_with("Boxes") { vec![PrintedFace { file: file.clone(), thicker, slant, only: None }] } else { vec![] }
            })
        };
        let open = |body: &str| crate::geometry::svg::svg_to_document(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><g transform=\"translate(0.4583 0)\">{body}</g></svg>"));
        let text = |attrs: &str, words: &str| format!("<text x=\"20\" y=\"60\" font-family=\"Boxes\" font-size=\"40\" stroke=\"none\" {attrs}>{words}</text>");
        // The boxes of letters whose pens are at these places, each `more` larger all round.
        let boxed = |fill: &str, letters: &[(char, f64)], more: f64| letters.iter().map(|(c, pen)| {
            let (x, w, h) = match c { 'A' => (4.0, 16.0, 28.0), 'B' => (16.0, 16.0, 28.0), _ => (4.0, 32.0, 32.0) };
            format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" stroke=\"none\" {fill}/>", 20.0 + pen + x - more, 60.0 - h - more, w + 2.0 * more, h + 2.0 * more)
        }).collect::<String>();
        let blue = "fill=\"rgb(30,60,90)\"";
        let spaced = format!("letter-spacing=\"0.25em\" {blue}");
        let (line, at) = ("A日 B", [('A', 0.0), ('日', 36.68), ('B', 90.04)]);
        let glyf = boxes::tables;
        let mut cases = vec![
            ("cut", faces(glyf(), 0.0, 0.0), text(&spaced, line), boxed(blue, &at, 0.0), line),
            ("compact", faces(boxes::compact(false), 0.0, 0.0), text(&spaced, line), boxed(blue, &at, 0.0), line),
            ("of a collection", faces(boxes::compact(true), 0.0, 0.0), text(&spaced, line), boxed(blue, &at, 0.0), line),
            ("as close as it is drawn", faces(glyf(), 0.0, 0.0), text(blue, "ABA"), boxed(blue, &[('A', 0.0), ('B', 26.68), ('A', 53.36)], 0.0), "ABA"),
            ("thicker", faces(glyf(), 0.1, 0.0), text(blue, "A B"), boxed(blue, &[('A', 0.0), ('B', 37.8)], 2.0), "A B"),
            // Its edge and its inside are one thing, faded once.
            ("thicker, faded", faces(glyf(), 0.1, 0.0), text("fill=\"rgb(30,60,90)\" fill-opacity=\"0.5\"", "A B"),
                boxed("fill=\"rgb(30,60,90)\" fill-opacity=\"0.5\"", &[('A', 0.0), ('B', 37.8)], 2.0), "A B"),
            ("thicker, of a colour that is seen through", faces(glyf(), 0.1, 0.0), text("fill=\"rgba(30,60,90,0.5)\"", "A B"),
                boxed("fill=\"rgba(30,60,90,0.5)\"", &[('A', 0.0), ('B', 37.8)], 2.0), "A B"),
            ("slanted", faces(glyf(), 0.0, 0.25), text(blue, "A"), format!("<path d=\"M24,60 L31,32 L47,32 L40,60 Z\" stroke=\"none\" {blue}/>"), "A"),
        ];
        // A letter the face has not is in the nearest of the standard ones, in its place.
        for (name, how, euro, b) in [("one it has not", blue, 26.68, 48.92), ("one it has not, spaced", &spaced, 36.68, 68.92)] {
            let alone = format!("{}<text x=\"{}\" y=\"60\" font-family=\"Helvetica\" font-size=\"40\" stroke=\"none\" {blue}>€</text>", boxed(blue, &[('A', 0.0), ('B', b)], 0.0), 20.0 + euro);
            cases.push((name, faces(glyf(), 0.0, 0.0), text(how, "A€B"), alone, "A€B"));
        }
        // A variable TrueType font (fvar + avar + gvar with IUP and composite shift) prints each
        // weight with its own instanced outlines and widths, without faking bold with a stroke.
        {
            let reg = std::rc::Rc::new(boxes::font(&boxes::variable_tables()).expect("variable font"));
            let bold = std::rc::Rc::new(reg.at_weight(700).expect("variable bold"));
            let var_faces: crate::geometry::pdf::Faces = std::rc::Rc::new(move |font: &str| {
                if !font.ends_with("Boxes") { return vec![]; }
                let file = if font.contains(" 700 ") || font.contains(" bold ") { bold.clone() } else { reg.clone() };
                vec![PrintedFace { file, thicker: 0.0, slant: 0.0, only: None }]
            });
            let bold_boxed = |letters: &[(char, f64)]| letters.iter().map(|(c, pen)| {
                let (x, w, h) = match c { 'A' => (4.0, 20.0, 30.0), 'B' => (18.0, 20.0, 30.0), _ => (4.0, 32.0, 32.0) };
                format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" stroke=\"none\" {blue}/>", 20.0 + pen + x, 60.0 - h, w, h)
            }).collect::<String>();
            cases.push((
                "variable weight",
                var_faces.clone(),
                text(&format!("font-weight=\"bold\" {blue}"), "A B"),
                bold_boxed(&[('A', 0.0), ('B', 40.0)]),
                "A B",
            ));
            cases.push((
                "two weights of one variable font",
                var_faces,
                text(blue, "A<tspan font-weight=\"bold\">B</tspan>"),
                format!("{}{}", boxed(blue, &[('A', 0.0)], 0.0), bold_boxed(&[('B', 26.68)])),
                "AB",
            ));
        }
        // A letter with a stroke has its edge drawn over its inside: the page strokes the
        // letters themselves. Four points wide, so that its sides are where
        // pixels meet: a reader moves the sides of a box there, and not those of a letter.
        {
            let red = "stroke=\"rgb(200,0,0)\" stroke-width=\"5.3333\"";
            let edged = |s: String, edge: &str| s.replace("stroke=\"none\"", edge);
            let inside_then_edge = |fill: &str, edge: &str, letters: &[(char, f64)]| boxed(fill, letters, 0.0) + &edged(boxed("fill=\"none\"", letters, 0.0), edge);
            let hollow = "fill=\"none\"";
            let (seen_through, faded) = ("stroke=\"rgba(200,0,0,0.5)\" stroke-width=\"5.3333\"", "stroke=\"rgb(200,0,0)\" stroke-width=\"5.3333\" stroke-opacity=\"0.5\"");
            let ab = [('A', 0.0), ('B', 37.8)];
            for (name, face, drawn, same_as, reads) in [
                ("an edge and no inside", (0.0, 0.0), edged(text(hollow, "A B"), red), edged(boxed(hollow, &ab, 0.0), red), "A B"),
                ("an edge and an inside", (0.0, 0.0), edged(text(blue, "A B"), red), inside_then_edge(blue, red, &ab), "A B"),
                ("an edge, spaced", (0.0, 0.0), edged(text(&spaced, line), red), inside_then_edge(blue, red, &at), line),
                ("an edge that is seen through", (0.0, 0.0), edged(text(blue, "A B"), seen_through), inside_then_edge(blue, seen_through, &ab), "A B"),
                ("an edge that is faded", (0.0, 0.0), edged(text(blue, "A B"), faded), inside_then_edge(blue, faded, &ab), "A B"),
                ("an edge of a slanted letter", (0.0, 0.25), edged(text(hollow, "A"), red), format!("<path d=\"M24,60 L31,32 L47,32 L40,60 Z\" {hollow} {red}/>"), "A"),
                // A letter made thicker has a thicker edge, as a canvas draws it.
                ("an edge of a thicker letter", (0.1, 0.0), edged(text(blue, "A B"), red),
                    boxed(blue, &ab, 2.0) + &edged(boxed(hollow, &ab, 0.0), "stroke=\"rgb(200,0,0)\" stroke-width=\"9.3333\""), "A B"),
            ] {
                cases.push((name, faces(glyf(), face.0, face.1), drawn, same_as, reads));
            }
            // One that the face has not is stroked too, in the face it is printed in. Spaced, so
            // that there is white between the edges whichever face a reader has for the €.
            let euro = |how: &str| format!("<text x=\"56.68\" y=\"60\" font-family=\"Helvetica\" font-size=\"40\" {how}>€</text>");
            let apart_enough = [('A', 0.0), ('B', 68.92)];
            cases.push(("an edge of one it has not", faces(glyf(), 0.0, 0.0), edged(text(&spaced, "A€B"), red),
                boxed(blue, &apart_enough, 0.0) + &euro(&format!("stroke=\"none\" {blue}"))
                    + &edged(boxed(hollow, &apart_enough, 0.0), red) + &euro(&format!("{red} {hollow}")), "A€B"));
        }
        let mut wrong = vec![];
        for (name, faces, drawn, same_as, reads) in &cases {
            let (pdf, twin) = (document_to_pdf_in(&open(drawn), faces), crate::geometry::pdf::document_to_pdf(&open(same_as)));
            let (Some((width, a)), Some((_, b))) = (drawn_page(&pdf), drawn_page(&twin)) else { return };
            let inked = b.chunks(3).filter(|p| p.iter().any(|v| *v < 250)).count();
            let off = apart(width, 3, &a, &b);
            if inked < 50 || off > 0 {
                let first: Vec<_> = strays(width, 3, &a, &b).into_iter().chain(strays(width, 3, &b, &a)).take(8)
                    .map(|i| format!("({}, {}) {:?} for {:?}", i % width, i / width, &a[i * 3..][..3], &b[i * 3..][..3])).collect();
                wrong.push(format!("{name}: {off} pixels differ of {inked} inked: {}", first.join(", ")));
            }
            // Without poppler's reader of words the pictures are still compared, every one.
            let Some(said) = crate::geometry::pdf::of_a_reader("pdftotext", &["-raw", "-", "-"], &pdf) else { continue };
            // Letters set far apart read as words of their own.
            let said = String::from_utf8_lossy(&said).trim().replace("A 日 B", "A日 B").replace("A € B", "A€B");
            if said != *reads { wrong.push(format!("{name}: reads {said:?}, not {reads:?}")); }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));

        // The Print dialog's word on fonts: none, the letters used, or all of them.
        let mut doc = open(&text(&spaced, line));
        let lent = faces(glyf(), 0.0, 0.0);
        let mut held = |how: &str| {
            doc.print_preferences.graphics.font_download = crate::document::print_preferences::font_download_from(how).unwrap();
            // How long each font of the file is, unpacked.
            String::from_utf8_lossy(&document_to_pdf_in(&doc, &lent)).split("/Length1 ").skip(1)
                .map(|rest| rest.split(' ').next().unwrap().parse().unwrap()).collect::<Vec<usize>>()
        };
        let (none, cut, whole) = (held("none"), held("subset"), held("complete"));
        assert!(none.is_empty() && cut.len() == 1 && whole.len() == 1 && cut < whole, "{none:?} {cut:?} {whole:?}");
    }

    /// Row 613: Skia's bold named instance (`gvar`) prints into PDF with its own bold
    /// outlines and widths (distinct from Regular, readable by `pdftotext`).
    #[test]
    fn a_variable_face_skia_bold_prints_as_bold() {
        use crate::geometry::{font_file::FontFile, pdf::{document_to_pdf_in, Faces, PrintedFace}};
        use crate::painter::corpus::apart;
        let Ok(bytes) = std::fs::read("/System/Library/Fonts/Supplemental/Skia.ttf") else { return };
        let reg = std::rc::Rc::new(FontFile::read(&bytes, "Skia-Regular").expect("Skia-Regular"));
        let bold = std::rc::Rc::new(FontFile::read(&bytes, "Skia-Regular_Bold").expect("Skia-Regular_Bold"));
        let make_faces = |file: std::rc::Rc<FontFile>| -> Faces {
            std::rc::Rc::new(move |font: &str| {
                if font.ends_with("Skia") { vec![PrintedFace { file: file.clone(), thicker: 0.0, slant: 0.0, only: None }] } else { vec![] }
            })
        };
        let doc = crate::geometry::svg::svg_to_document(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\"><g>\
             <text x=\"20\" y=\"60\" font-family=\"Skia\" font-size=\"24\" font-weight=\"bold\" fill=\"rgb(30,60,90)\" stroke=\"none\">Skia, its own bold</text>\
             </g></svg>",
        );
        let pdf_bold = document_to_pdf_in(&doc, &make_faces(bold));
        let pdf_reg = document_to_pdf_in(&doc, &make_faces(reg));
        assert!(String::from_utf8_lossy(&pdf_bold).contains("+Skia-Regular_Bold"), "PDF embeds Skia-Regular_Bold");
        let (Some((w, px_bold)), Some((_, px_reg))) = (drawn_page(&pdf_bold), drawn_page(&pdf_reg)) else { return };
        let ink = |px: &[u8]| px.chunks(3).filter(|p| p.iter().any(|v| *v < 250)).count();
        let (ink_bold, ink_reg) = (ink(&px_bold), ink(&px_reg));
        assert!(ink_bold > ink_reg + 150, "Skia Bold ({ink_bold} inked) should be noticeably heavier than Regular ({ink_reg} inked)");
        let off = apart(w, 3, &px_bold, &px_reg);
        assert!(off > 100, "Skia Bold vs Regular differed by only {off} pixels");
        let Some(said) = crate::geometry::pdf::of_a_reader("pdftotext", &["-raw", "-", "-"], &pdf_bold) else { return };
        assert_eq!(String::from_utf8_lossy(&said).trim(), "Skia, its own bold");
    }

    /// Outline Stroke (STROKES.md): with every stroke a shape of its own a drawing
    /// looks as it did, over `paint/outline_stroke.json` and the drawings of
    /// `paint/strokes.json`, read from the page as a PDF reader draws it. The Mac's
    /// reader is `Tests/Canvas/OutlineStrokeTests.swift`.
    #[test]
    fn an_outlined_stroke_looks_as_the_stroke() {
        use crate::geometry::outline_stroke::{has_stroke, outlined};
        use crate::painter::corpus::apart;
        let own: serde_json::Value = serde_json::from_str(&read_fixture("paint/outline_stroke.json")).unwrap();
        let strokes: serde_json::Value = serde_json::from_str(&read_fixture("paint/strokes.json")).unwrap();
        let _brushes = crate::algorithms::brush_json::register_brush_libraries(strokes["brushes"].clone());
        let cases: Vec<_> = own["cases"].as_array().unwrap().iter().chain(strokes["cases"].as_array().unwrap()).collect();
        assert!(cases.len() >= 124, "the corpus shrank");
        let mut wrong = vec![];
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let doc = crate::geometry::svg::svg_to_document(&format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><defs>{}</defs><g>{}</g></svg>",
                c["defs"].as_str().unwrap_or_default(), c["drawn"].as_str().unwrap()));
            let resolver = crate::document::id_index::DocResolver::new(&doc);
            let Some(new) = outlined(doc.get_element(&vec![0, 0]).unwrap(), &resolver) else {
                // Nothing of a stroke is seen in these.
                if !name.ends_with("without_a_stroke") && !name.ends_with("with_butt_caps") { wrong.push(format!("{name}: not outlined")) }
                continue
            };
            if has_stroke(&new, &resolver) { wrong.push(format!("{name}: a stroke is left")) }
            // The reader moves a line of a point or less to whole pixels, and does not
            // join the last dash of a closed line to its first as the browser does.
            if name.contains("bristle") || name.contains("hollow_arrow") || name.starts_with("dashes_round_a_box") { continue }
            let after = doc.replace_element(&vec![0, 0], new);
            let (Some((width, a)), Some((_, b))) = (printed_page(&doc), printed_page(&after)) else { break };
            let inked = a.chunks(3).filter(|p| p.iter().any(|v| *v < 250)).count();
            let off = apart(width, 3, &a, &b);
            if inked < 50 || off > 2 { wrong.push(format!("{name}: {off} pixels differ of {inked} inked")) }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// `active_document.selection_has_stroke_to_outline`, by
    /// `algorithms/has_stroke_to_outline.json`, and that the command does
    /// something exactly where it says so.
    #[test]
    fn has_stroke_to_outline_says_where_the_command_works() {
        use crate::document::{controller::Controller, document::ElementSelection};
        let data: serde_json::Value = serde_json::from_str(&read_fixture("algorithms/has_stroke_to_outline.json")).unwrap();
        for c in data["cases"].as_array().unwrap() {
            let mut doc = svg_to_document(&read_fixture(&format!("svg/{}", data["svg"].as_str().unwrap())));
            doc.selection = c["selection"].as_array().unwrap().iter()
                .map(|p| ElementSelection::all(serde_json::from_value(p.clone()).unwrap())).collect();
            assert_eq!(Controller::has_stroke_to_outline(&doc), c["has"], "{c}");
            let mut model = Model::new(doc.clone(), None);
            Controller::outline_stroke(&mut model, serde_json::Value::Null);
            assert_eq!(document_to_test_json(model.document()) != document_to_test_json(&doc), c["has"], "{c}: done");
        }
    }

    /// Outline Stroke joins 5 000 dashes or stamps and leaves a stroke of more as it is.
    /// The Mac's twin is `aStrokeOfTooManyPiecesIsLeft`.
    #[test]
    fn a_stroke_of_too_many_pieces_is_left() {
        let strokes: serde_json::Value = serde_json::from_str(&read_fixture("paint/strokes.json")).unwrap();
        let _brushes = crate::algorithms::brush_json::register_brush_libraries(strokes["brushes"].clone());
        for (wears, long, done) in [
            ("stroke-dasharray=\"3 1\"", 4900, true), ("stroke-dasharray=\"3 1\"", 5100, false),
            ("stroke-dasharray=\"3 1 1 3\"", 4900, true), ("stroke-dasharray=\"3 1 1 3\"", 5100, false),
            ("stroke-dasharray=\"3 1\" data-jas-dash-align-anchors=\"true\"", 5100, false),
        ] {
            let doc = crate::geometry::svg::svg_to_document(&format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\"><path d=\"M0,0 L{},0\" fill=\"none\" stroke=\"#ff0000\" {wears}/></svg>", 4 * long));
            let resolver = crate::document::id_index::DocResolver::new(&doc);
            let new = crate::geometry::outline_stroke::outlined(doc.get_element(&vec![0, 0]).unwrap(), &resolver);
            assert_eq!(new.is_some(), done, "{wears} along {long}");
        }
        // Dashes a fiftieth as long as the line is wide, on a ring of 120 corners.
        let ring: String = (0..120).map(|i| {
            let a = i as f64 * std::f64::consts::PI / 60.0;
            format!("{}{:.2},{:.2} ", if i == 0 { "M" } else { "L" }, 20.0 + 12.0 * a.cos(), 20.0 + 12.0 * a.sin())
        }).collect();
        for (dash, done) in [("", true), ("stroke-dasharray=\"8 1 1 7 6\" data-jas-dash-align-anchors=\"true\"", false)] {
            let doc = crate::geometry::svg::svg_to_document(&format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"{ring}Z\" fill=\"none\" stroke=\"#ff0000\" stroke-width=\"96\" {dash}/></svg>"));
            let resolver = crate::document::id_index::DocResolver::new(&doc);
            assert_eq!(crate::geometry::outline_stroke::outlined(doc.get_element(&vec![0, 0]).unwrap(), &resolver).is_some(), done, "{dash}");
        }
    }

    /// THE PRINTED PAGE IS THE DRAWING (PRINT.md, What is printed): the corpora
    /// the canvases are held to, read from the page as a PDF reader draws it. Each
    /// case beside its twin, and the colours a blend or a fade gives. The Mac's
    /// reader is `Tests/Canvas/PrintedPageTests.swift`.
    #[test]
    fn the_printed_page_is_the_drawing() {
        use crate::painter::corpus::apart;
        let open = |defs: &str, body: &str| crate::geometry::svg::svg_to_document(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><defs>{defs}</defs><g>{body}</g></svg>"));
        let masked = |doc: crate::document::document::Document, artwork: Option<&str>| {
            let Some(artwork) = artwork else { return doc };
            let mut elem = doc.get_element(&vec![0, 0]).unwrap().clone();
            elem.common_mut().mask = Some(Box::new(crate::geometry::element::Mask {
                subtree: Box::new(open("", artwork).get_element(&vec![0, 0]).unwrap().clone()),
                clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
            }));
            doc.replace_element(&vec![0, 0], elem)
        };
        let (mut wrong, mut compared) = (vec![], 0);
        for (file, corpus, drawn) in [
            ("strokes", read_fixture("paint/strokes.json"), "drawn"), ("scaled_shapes", read_fixture("paint/scaled_shapes.json"), "scaled"),
            ("live_copies", read_fixture("paint/live_copies.json"), "copy"), ("printed", read_fixture("paint/printed.json"), "drawn"),
            ("text", read_fixture("paint/text.json"), "drawn"),
        ] {
            let corpus: serde_json::Value = serde_json::from_str(&corpus).unwrap();
            let _brushes = crate::algorithms::brush_json::register_brush_libraries(corpus["brushes"].clone());
            for c in corpus["cases"].as_array().unwrap() {
                let name = format!("{file}: {}", c["name"].as_str().unwrap());
                // A mask under the operation, and a colour the copy takes: the canvas's own readers have them.
                if !c["child_mask"].is_null() || !c["fill"].is_null() { continue }
                let page = |side: &str| {
                    let own = if side == "same_as" { c["same_defs"].as_str() } else { None };
                    let defs = own.or(c["defs"].as_str()).unwrap_or_default();
                    printed_page(&masked(open(defs, c[side].as_str().unwrap()), c["mask"].as_str()))
                };
                let (Some((width, a)), Some((_, b))) = (page(drawn), page("same_as")) else { return };
                let inked = b.chunks(3).filter(|p| p.iter().any(|v| *v < 250)).count();
                let off = apart(width, 3, &a, &b);
                if inked < 50 || off > 0 { wrong.push(format!("{name}: {off} pixels differ of {inked} inked")); }
                compared += 1;
            }
        }
        let corpus: serde_json::Value = serde_json::from_str(&read_fixture("paint/masks.json")).unwrap();
        for c in corpus["cases"].as_array().unwrap() {
            let wrap = c["wrap"].as_str().unwrap_or("<g>");
            let page = |side: &str, mask: bool| {
                let doc = open("", &format!("{wrap}{}</g>", c[side].as_str().unwrap()));
                let mut elem = doc.get_element(&vec![0, 0, 0]).unwrap().clone();
                if mask {
                    elem.common_mut().mask = Some(Box::new(crate::geometry::element::Mask {
                        subtree: Box::new(open("", c["mask"].as_str().unwrap()).get_element(&vec![0, 0]).unwrap().clone()),
                        clip: c["clip"] == true, invert: c["invert"] == true, disabled: false, linked: true, unlink_transform: None,
                    }));
                }
                printed_page(&doc.replace_element(&vec![0, 0, 0], elem))
            };
            let (Some((width, a)), Some((_, b))) = (page("drawn", true), page("same_as", false)) else { return };
            let off = apart(width, 3, &a, &b);
            if off > 0 { wrong.push(format!("masks: {}: {off} pixels differ", c["name"])); }
            compared += 1;
        }
        // A page set to isolate, to knock out, or both, over its artboard's colour.
        use crate::document::paint::a7_fixture as a7;
        for (name, isolated, knockout) in a7::REGIMES {
            let mut doc = a7::document(isolated, knockout);
            let mut board = crate::document::artboard::Artboard::default_with_id("a".into());
            (board.x, board.y, board.width, board.height) = (0.0, 0.0, a7::W as f64, a7::H as f64);
            board.fill = crate::document::artboard::ArtboardFill::Color("#cccc33".into());
            doc.artboards = vec![board];
            // With a layer between them that draws nothing the two are the same.
            let mut between = doc.layers[0].clone();
            between.children_mut().unwrap().clear();
            doc.layers.insert(1, between);
            let Some((width, px)) = printed_page(&doc) else { return };
            for x in [a7::OVERLAP_X, a7::LEAF_X, a7::OUTSIDE_X] {
                let i = (a7::Y as usize * width + x as usize) * 3;
                let (got, want) = (&px[i..i + 3], a7::expect(isolated, knockout, &a7::children_at(x)));
                if got.iter().zip(want).any(|(g, w)| (*g as i32 - w).abs() > 4) { wrong.push(format!("the page, {name}: at {x} {got:?}, want {want:?}")); }
            }
            compared += 1;
        }
        // A gradient on a page that knocks out is where it is on one that does not. It
        // goes down the page: one put down upside down would not show across it.
        let ramps = |knockout: bool| {
            let mut doc = crate::geometry::svg::svg_to_document(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><defs><linearGradient id=\"a\" x2=\"0\" y2=\"1\"><stop offset=\"0\" stop-color=\"red\"/><stop offset=\"1\" stop-color=\"blue\"/></linearGradient></defs>\
                 <g><rect x=\"20\" y=\"300\" width=\"100\" height=\"60\" fill=\"url(#a)\"/></g><g><rect x=\"200\" y=\"40\" width=\"100\" height=\"60\" fill=\"url(#a)\"/></g></svg>");
            doc.document_setup.page_knockout_group = knockout;
            printed_page(&doc)
        };
        let (Some((width, a)), Some((_, b))) = (ramps(true), ramps(false)) else { return };
        let (red, off) = (b.chunks(3).filter(|p| p[0] > 200 && p[1] < 60).count(), apart(width, 3, &a, &b));
        if red < 200 || off > 0 { wrong.push(format!("gradients on a page that knocks out: {off} pixels differ, {red} are red where it does not")); }
        compared += 1;
        // A drawing made in small units, under the small scale that brings it to the
        // page, is where the same one in the page's units is.
        let square = |body: &str| printed_page(&open("", body));
        let (Some((width, a)), Some((_, b))) = (
            square("<g transform=\"scale(.0012345)\"><rect x=\"81004.4552\" y=\"202511.1381\" width=\"97205.3463\" height=\"64803.5642\"/></g>"),
            square("<g><rect x=\"100\" y=\"250\" width=\"120\" height=\"80\"/></g>"),
        ) else { return };
        let (black, off) = (b.chunks(3).filter(|p| p[0] < 60).count(), apart(width, 3, &a, &b));
        if black < 5000 || off > 0 { wrong.push(format!("under a small scale: {off} pixels differ of {black} black")); }
        compared += 1;
        // The drawing stops at the bleed: the marks have the rest of the page.
        let mut doc = open("", "<rect x=\"-400\" y=\"-400\" width=\"1200\" height=\"1200\" fill=\"rgb(220,20,60)\" stroke=\"none\"/>");
        let mut board = crate::document::artboard::Artboard::default_with_id("a".into());
        (board.x, board.y, board.width, board.height) = (0.0, 0.0, 100.0, 100.0);
        doc.artboards = vec![board];
        let marks = &mut doc.print_preferences.marks_and_bleed;
        (marks.trim_marks, marks.use_document_bleed, marks.mark_offset) = (true, false, 6.0);
        (marks.bleed_left, marks.bleed_right, marks.bleed_top, marks.bleed_bottom) = (10.0, 10.0, 10.0, 10.0);
        let Some((width, px)) = printed_page(&doc) else { return };
        let row = &px[width * 3 * 60..width * 3 * 61];
        let red = row.chunks(3).filter(|p| *p == [220, 20, 60]).count();
        if width != 160 || red != 120 { wrong.push(format!("the bleed: {red} of {width} across are red, want 120 of 160")); }
        compared += 1;
        // This reader paints a pixel of a gradient in the colour of the pixel's top
        // left corner, where the corpus has the colour in the middle: half a pixel
        // is 10 of 255 on a steep one. At four dots a point one of them has its
        // corner in that middle. The drawings are 75 points across.
        for (name, doc, at) in crate::document::paint::blend_corpus::cases() {
            let Some((width, px)) = drawn_by(&["-r", "288", "-x", "0", "-y", "0", "-W", "304", "-H", "304"], &crate::geometry::pdf::document_to_pdf(&doc)) else { return };
            wrong.extend(crate::document::paint::blend_corpus::wrong(&name, &at, |x, y| {
                let i = ((4 * y as usize + 2) * width + 4 * x as usize + 2) * 3;
                [px[i], px[i + 1], px[i + 2]]
            }));
            compared += 1;
        }
        assert!(compared >= 249, "only {compared} pages compared");
        assert!(wrong.is_empty(), "{} wrong of {compared}:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// Bootstrap: cargo test generate_copy_payload_expected -- --ignored
    #[test]
    #[ignore]
    fn generate_copy_payload_expected() {
        let cases: serde_json::Value =
            serde_json::from_str(&read_fixture("clipboard/copy_payload.json")).unwrap();
        for case in cases.as_array().unwrap() {
            if let Some(f) = case["expected_svg"].as_str() {
                std::fs::write(format!("{FIXTURES}/clipboard/{f}"), copy_payload_of(case).unwrap()).unwrap();
            }
        }
    }

    /// THE INPUT SCRIPTS (docs/TESTING.md section 6): one per spec item, shared
    /// by level 1 (each port's core, here) and level 2 (each live app). Level 1
    /// supplies the EXPECTED read-back. A script is a gesture case with `steps`:
    /// its pointer steps are the gesture events; any other step this runner
    /// cannot replay yet is REFUSED by name, never skipped; and the script must
    /// end on `{"read": "document"}`, or it asserts nothing.
    const SCRIPT_FIXTURES: &[&str] = &["artboard.drag_carries_a_turned_layers_member.json",
                                       "artboard.drag_then_undo.json", "path_eraser.drag_then_undo.json",
                                       // Row 518: gestures and keys that alternate.
                                       "rotate.turn_move_turn.json", "selection.drag_two_shapes_then_undo.json",
                                       "selection.drag.json", "rect.draw.json", "ellipse.draw.json", "line.draw.json", "polygon.draw.json",
                                       "shortcut.delete.json", "shortcut.undo.json", "rounded_rect.draw.json", "star.draw.json", "pencil.draw.json", "rect.draw_shift.json", "partial_selection.marquee.json", "shortcut.redo.json", "ellipse.draw_shift.json", "selection.drag_alt.json", "magic_wand.click.json", "shortcut.nudge.json"];

    #[cfg(feature = "web")]
    fn script_as_gesture_case(script: &serde_json::Value) -> serde_json::Value {
        let item = script["item"].as_str().expect("a script names its spec item");
        let steps = script["steps"].as_array().expect("a script has steps");
        assert_eq!(steps.last(), Some(&serde_json::json!({"read": "document"})),
                   "script {item}: must end on a document read");
        let mut events = vec![];
        for (i, st) in steps[..steps.len() - 1].iter().enumerate() {
            match (st.get("kind").and_then(|k| k.as_str()), st.get("key").and_then(|k| k.as_str())) {
                (Some("press" | "move" | "release" | "double_click"), _) => events.push(st.clone()),
                // A KEY step (the key corpus's chord form): the engine's key
                // order, `replay::replay_key`. The engine takes no `meta`.
                (None, Some(key)) => {
                    assert!(!st.get("meta").and_then(|v| v.as_bool()).unwrap_or(false),
                            "script {item}: step {i} {st} carries meta, which the engine's key route does not take");
                    let mut ev = serde_json::json!({"kind": "key", "key": key});
                    for m in ["ctrl", "shift", "alt"] {
                        if let Some(v) = st.get(m) { ev[m] = v.clone(); }
                    }
                    events.push(ev);
                }
                _ => panic!("script {item}: step {i} {st} is not replayable at level 1 yet (pointer and key steps only)"),
            }
        }
        serde_json::json!({
            "name": item, "setup_svg": script["setup_svg"], "tool": script["tool"],
            "app_state": script.get("app_state").cloned().unwrap_or(serde_json::json!({})),
            // A script is driven in a fresh app, whose document holds the paint
            // its panels show (COLOR.md); a gesture case states its own.
            "paint": fresh_paint(), "events": events,
        })
    }

    #[cfg(feature = "web")]
    /// The fill and the stroke in hand in an app just started.
    fn fresh_paint() -> serde_json::Value {
        use crate::geometry::test_json::{fill_json, stroke_json};
        let st = crate::workspace::app_state::AppState::new();
        let read = |s: String| serde_json::from_str::<serde_json::Value>(&s).unwrap();
        serde_json::json!({"fill": read(fill_json(&st.app_default_fill)), "stroke": read(stroke_json(&st.app_default_stroke))})
    }

    #[cfg(feature = "web")]
    #[test]
    /// G11's double_click pointer step (jas STATUS-flask 756) at level 1 in the
    /// gesture runner: press, release, press, release, double on
    /// complex_document.svg's group [0, 2], then a click, selects [0, 2, 0];
    /// the control (no double) selects [0, 2]. The point is read from the fixture.
    fn a_script_double_click_step_replays_in_the_gesture_runner() {
        let doc = crate::geometry::svg::svg_to_document(&read_fixture("svg/complex_document.svg"));
        let (x, y) = match doc.get_element(&vec![0, 2, 0].into()) {
            Some(crate::geometry::element::Element::Line(l)) => ((l.x1 + l.x2) / 2.0, (l.y1 + l.y2) / 2.0),
            other => panic!("the fixture's [0, 2, 0] is not a line: {other:?}"),
        };
        let script = |double: bool| {
            let click = |k: &str| serde_json::json!({"kind": k, "x": x, "y": y});
            let mut steps = vec![click("press"), click("release"), click("press"), click("release")];
            if double { steps.push(click("double_click")); }
            steps.extend([click("press"), click("release"), serde_json::json!({"read": "document"})]);
            serde_json::json!({"item": "g11", "setup_svg": "complex_document.svg", "tool": "selection",
                               "app_state": {}, "steps": steps})
        };
        let paths = |tc: serde_json::Value| -> Vec<serde_json::Value> {
            let v: serde_json::Value = serde_json::from_str(&run_gesture_test(&script_as_gesture_case(&tc))).unwrap();
            v["selection"].as_array().cloned().unwrap_or_default().iter().map(|s| s["path"].clone()).collect()
        };
        assert_eq!(paths(script(true)), vec![serde_json::json!([0, 2, 0])], "isolated: the click selects the child");
        assert_eq!(paths(script(false)), vec![serde_json::json!([0, 2])], "no double: the click selects the group");
    }

    #[cfg(feature = "web")]
    #[test]
    fn script_corpus() {
        assert!(!SCRIPT_FIXTURES.is_empty());
        for f in SCRIPT_FIXTURES {
            let script: serde_json::Value =
                serde_json::from_str(&read_fixture(&format!("input_scripts/{f}"))).unwrap();
            let expected = read_fixture(&format!("input_scripts/{}", script["expected_json"].as_str().unwrap()));
            let actual = run_gesture_test(&script_as_gesture_case(&script));
            assert_eq!(actual, expected.trim(), "script {f}: the level-1 read-back moved");
        }
    }

    #[cfg(feature = "web")]
    /// The width a scaled element's stroke is DRAWN at: the recorded stroke
    /// width times sqrt|det| of the transform stack around it (both backends
    /// stroke in the transformed space). One rect, one stroke.
    fn drawn_stroke_width(doc: &crate::document::document::Document) -> f64 {
        use crate::geometry::element::Transform;
        use crate::painter::recording::{Command, RecordingPainter};
        let mut rec = RecordingPainter::new();
        crate::document::paint::emit_document(&mut rec, doc);
        let mut stack: Vec<Transform> = vec![Transform::IDENTITY];
        let mut drawn = vec![];
        for c in rec.commands() {
            match c {
                Command::PushState { transform } => {
                    let top = *stack.last().unwrap();
                    stack.push(top.multiply(transform));
                }
                Command::PopState => { stack.pop(); }
                Command::StrokeRect { stroke, .. } | Command::StrokePath { stroke, .. } => {
                    let m = stack.last().unwrap();
                    drawn.push(stroke.width * (m.a * m.d - m.b * m.c).abs().sqrt());
                }
                _ => {}
            }
        }
        assert_eq!(drawn.len(), 1, "one stroke expected: {:?}", rec.commands());
        drawn[0]
    }

    #[cfg(feature = "web")]
    /// SCALE_TOOL.md § Apply behavior: with Scale Strokes the stroke width is
    /// multiplied by sqrt|sx*sy|, and without it the width is preserved. So a
    /// 150 % scale of a 2-unit stroke is DRAWN at 3 with the option and at 2
    /// without, whatever representation the document stores.
    #[test]
    fn a_scaled_strokes_drawn_width_follows_scale_strokes() {
        // The same rect bare, and inside a group that is what is selected: a
        // group has no stroke, so the factor must reach its leaves.
        let bare = read_fixture("svg/rect_with_stroke.svg");
        let grouped = bare.replace("<rect ", "<g><rect ").replace("/>\n  </g>", "/></g>\n  </g>");
        assert!(grouped.contains("<g><rect ") && grouped.contains("/></g>"), "the grouped setup: {grouped}");
        let mut wrong = vec![];
        for (setup, svg) in [("bare", &bare), ("grouped", &grouped)] {
        for (scale_strokes, want) in [(true, 3.0), (false, 2.0)] {
            let tc = serde_json::json!({
                "name": "drawn", "setup_svg": "rect_with_stroke.svg", "selection": [[0, 0]],
                "actions": [{"action": "scale_options_confirm", "params": {
                    "uniform": true, "uniform_pct": 150, "horizontal_pct": 100, "vertical_pct": 100,
                    "scale_strokes": scale_strokes, "scale_corners": false, "preview": false, "copy": false}}],
            });
            let st = crate::recorder::replay::run_action_case(&tc, svg);
            let doc = st.tabs[st.active_tab].model.document().clone();
            // The setup's width is 2.6667 px = 2.000025 pt.
            let got = drawn_stroke_width(&doc) / 2.000025 * 2.0;
            if (got - want).abs() >= 1e-3 {
                wrong.push(format!("{setup} scale_strokes={scale_strokes}: drawn at {got}, want {want}"));
            }
        }
        }
        assert!(wrong.is_empty(), "a 2-unit stroke scaled 150 %: {wrong:?}");
    }

    #[cfg(feature = "web")]
    /// Every point of every filled path, through the transform stack around
    /// it: the geometry as DRAWN.
    fn drawn_fill_points(doc: &crate::document::document::Document) -> Vec<(f64, f64)> {
        use crate::geometry::element::{PathCommand, Transform};
        use crate::painter::recording::{Command, RecordingPainter};
        let mut rec = RecordingPainter::new();
        crate::document::paint::emit_document(&mut rec, doc);
        let mut stack: Vec<Transform> = vec![Transform::IDENTITY];
        let mut pts = vec![];
        for c in rec.commands() {
            match c {
                Command::PushState { transform } => { let top = *stack.last().unwrap(); stack.push(top.multiply(transform)); }
                Command::PopState => { stack.pop(); }
                Command::FillPath { path, .. } => {
                    let m = *stack.last().unwrap();
                    for pc in path {
                        match *pc {
                            PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => pts.push(m.apply_point(x, y)),
                            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                                pts.push(m.apply_point(x1, y1)); pts.push(m.apply_point(x2, y2)); pts.push(m.apply_point(x, y));
                            }
                            PathCommand::QuadTo { x1, y1, x, y } => {
                                pts.push(m.apply_point(x1, y1)); pts.push(m.apply_point(x, y));
                            }
                            PathCommand::ClosePath => {}
                            // An arc's radii are local: under an axis-aligned
                            // transform (b = c = 0, asserted) they draw at
                            // rx·|a| and ry·|d|, carried as a pseudo-point.
                            PathCommand::ArcTo { rx, ry, x, y, .. } => {
                                assert!(m.b.abs() < 1e-12 && m.c.abs() < 1e-12, "axis-aligned only: {m:?}");
                                pts.push(m.apply_point(x, y)); pts.push((rx * m.a.abs(), ry * m.d.abs()));
                            }
                            other => panic!("drawn_fill_points does not read {other:?}"),
                        }
                    }
                }
                _ => {}
            }
        }
        pts
    }

    #[cfg(feature = "web")]
    /// SCALE_TOOL.md § Apply behavior, Scale Corners: ON scales a rounded
    /// rect's radii with it (rx ← rx·|sx|), OFF keeps them. So a 150 % scale of
    /// a 72 × 36 rect with radius 6 about its centre is DRAWN as the 108 × 54
    /// rect at (-18, -9) with radius 9 (ON) or 6 (OFF), whatever the document
    /// stores.
    #[test]
    fn a_scaled_rounded_rects_drawn_radius_follows_scale_corners() {
        let svg = |x: f64, y: f64, w: f64, h: f64, r: f64| format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 96 48" width="96" height="48">
  <g inkscape:groupmode="layer" inkscape:label="Layer 1">
    <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" ry="{r}" fill="rgb(0,0,255)" stroke="none"/>
  </g>
</svg>"#);
        // SVG px; the codec reads 0.75 pt per px, so build both from one unit.
        let setup = svg(0.0, 0.0, 96.0, 48.0, 8.0);
        let mut wrong = vec![];
        for (scale_corners, r) in [(true, 12.0), (false, 8.0)] {
            let tc = serde_json::json!({
                "name": "drawn", "setup_svg": "inline", "selection": [[0, 0]],
                "actions": [{"action": "scale_options_confirm", "params": {
                    "uniform": true, "uniform_pct": 150, "horizontal_pct": 100, "vertical_pct": 100,
                    "scale_strokes": true, "scale_corners": scale_corners, "preview": false, "copy": false}}],
            });
            let st = crate::recorder::replay::run_action_case(&tc, &setup);
            let got = drawn_fill_points(st.tabs[st.active_tab].model.document());
            let want_doc = crate::geometry::svg::svg_to_document(&svg(-24.0, -12.0, 144.0, 72.0, r));
            let want = drawn_fill_points(&want_doc);
            let far = got.len() != want.len() || got.iter().zip(&want)
                .any(|(a, b)| (a.0 - b.0).abs() > 1e-3 || (a.1 - b.1).abs() > 1e-3);
            if far || got.is_empty() {
                wrong.push(format!("scale_corners={scale_corners}: drawn {got:?}\n  want {want:?}"));
            }
        }
        assert!(wrong.is_empty(), "a radius-8 px rect scaled 150 %: {}", wrong.join("\n"));
    }

    #[cfg(feature = "web")]
    /// Bootstrap: cargo test generate_script_expected -- --ignored
    #[test]
    #[ignore]
    fn generate_script_expected() {
        for f in SCRIPT_FIXTURES {
            let script: serde_json::Value =
                serde_json::from_str(&read_fixture(&format!("input_scripts/{f}"))).unwrap();
            let path = format!("{}/input_scripts/{}", FIXTURES, script["expected_json"].as_str().unwrap());
            std::fs::write(&path, run_gesture_test(&script_as_gesture_case(&script))).unwrap();
        }
    }

    #[cfg(feature = "web")]
    /// Bootstrap helper: generate expected JSON for gesture tests.
    /// Run with: cargo test generate_gesture_expected -- --ignored --nocapture
    #[test]
    #[ignore]
    fn generate_gesture_expected() {
        for fixture in GESTURE_FIXTURES {
            let json_str = read_fixture(&format!("gestures/{}", fixture));
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            for tc in tests.as_array().unwrap() {
                let name = tc["name"].as_str().unwrap();
                let expected_file = tc["expected_json"].as_str().unwrap();
                let actual = run_gesture_test(tc);
                let path = format!("{}/gestures/{}", FIXTURES, expected_file);
                std::fs::write(&path, &actual)
                    .unwrap_or_else(|e| panic!("Failed to write {}: {}", path, e));
                eprintln!("Generated: {} -> {}", name, expected_file);
            }
        }
    }

    // ===============================================================
    // THE CIRCLE INVARIANT — a Shift-constrained draw is SQUARE
    // BIT-EXACTLY, at any zoom and any pan.
    //
    //     ellipse.rx == ellipse.ry        rect.width == rect.height
    //
    // Built as a CHECKER with a GENERATIVE lane rather than as more
    // gesture vectors, because vectors are the wrong instrument here.
    // DYADICSIDE fixed the cause (the constrained side is CARRIED in
    // `doc_w`/`doc_h`, never RECOVERED by re-subtracting the anchor)
    // but pinned it with two hand-picked drags, and the round trip
    // `(anchor + side) - anchor` only loses an ulp when the sum crosses
    // a binade — so most candidate vectors are exact BY LUCK and the
    // original defect needed a SEARCHED-FOR vector to show itself.
    //
    // Three lanes, in the ruled order — the checker is the law, the
    // corpus is its witnesses, the generative lane is its growing
    // confidence:
    //
    //   `check_shift_constrain`      the predicate (the law)
    //   `shift_constrain_witnesses`  the named corpus, deterministic
    //   `shift_constrain_generative` fresh vectors, fresh seed each run
    //
    // All three read test_fixtures/properties/shift_constrain_square.json,
    // whose `_doc` carries the full rationale. Mirrored in Swift as
    // `checkShiftConstrain` / `shiftConstrainWitnesses` /
    // `shiftConstrainGenerative` (JasSwift/Tests/CrossLanguageTests.swift).
    // ---------------------------------------------------------------

    /// One Shift-constrained draw, in the terms the checker takes: the
    /// view it happens on and the two viewport points that bracket it.
    #[cfg(feature = "web")]
    #[derive(Clone, Copy, Debug)]
    struct ShiftDraw {
        zoom: f64,
        offset_x: f64,
        offset_y: f64,
        press_x: f64,
        press_y: f64,
        release_x: f64,
        release_y: f64,
    }

    #[cfg(feature = "web")]
    impl ShiftDraw {
        /// The gesture case this draw denotes: press, one dragging move
        /// with Shift held, release at the same point with Shift held.
        /// Shaped for `run_gesture_model`, so the checker drives the
        /// PRODUCTION CanvasTool seam through the same shared replay
        /// path the gesture corpus uses — not a private re-derivation
        /// of what the tool would have done.
        fn gesture_case(&self, tool: &str, setup_svg: &str, viewport: (f64, f64)) -> serde_json::Value {
            serde_json::json!({
                "name": format!("shift_constrain/{tool}"),
                "setup_svg": setup_svg,
                "tool": tool,
                "view": {
                    "zoom_level": self.zoom,
                    "view_offset_x": self.offset_x,
                    "view_offset_y": self.offset_y,
                    "viewport_w": viewport.0,
                    "viewport_h": viewport.1,
                },
                "events": [
                    { "kind": "press", "x": self.press_x, "y": self.press_y },
                    { "kind": "move", "x": self.release_x, "y": self.release_y,
                      "dragging": true, "shift": true },
                    { "kind": "release", "x": self.release_x, "y": self.release_y,
                      "shift": true },
                ],
            })
        }
    }

    /// THE CHECKER. Replay `draw` with `tool` and rule the committed
    /// element legal: it must EXIST at `path`, and its two named fields
    /// must be the SAME double.
    ///
    /// Returns `None` when legal, `Some(complaint)` when not — a
    /// predicate rather than an assertion, so the generative lane can
    /// collect several failures and report the shape of them instead of
    /// aborting on the first.
    ///
    /// The equality is `==`, with no tolerance band, deliberately. A
    /// circle is a circle only if the radii are the same double: the
    /// model types the shape by comparing them and the 4-decimal-place
    /// canonical golden cannot see a 1e-14 gap, so an "almost equal"
    /// pair is exactly the defect this exists to catch.
    ///
    /// Mirrors Swift `checkShiftConstrain`.
    #[cfg(feature = "web")]
    fn check_shift_constrain(
        draw: &ShiftDraw,
        tool: &str,
        fields: (&str, &str),
        setup_svg: &str,
        path: &Vec<usize>,
        viewport: (f64, f64),
    ) -> Option<String> {
        let case = draw.gesture_case(tool, setup_svg, viewport);
        let model = run_gesture_model(&case);
        let Some(el) = model.document().get_element(path) else {
            return Some(format!(
                "{tool}: nothing was committed at path {path:?} — the 1-pixel \
                 commit guard suppressed the draw, so this case asserts nothing"
            ));
        };
        // `gesture_exact_field` panics on a field it does not carry —
        // the same explicit table the `expected_exact` channel reads,
        // so a fixture naming an unreadable field fails loudly.
        let a = gesture_exact_field(el, fields.0);
        let b = gesture_exact_field(el, fields.1);
        if a == b {
            return None;
        }
        Some(format!(
            "{tool}: {} = {a:?} but {} = {b:?} (delta {:e}) — a Shift-constrained \
             draw must be square BIT-EXACTLY; view zoom={:?} offset=({:?}, {:?}), \
             press=({:?}, {:?}), release=({:?}, {:?})",
            fields.0, fields.1, b - a,
            draw.zoom, draw.offset_x, draw.offset_y,
            draw.press_x, draw.press_y, draw.release_x, draw.release_y
        ))
    }

    /// THE MUTANT — the PRE-DYADICSIDE spelling, kept so the checker's
    /// teeth can be measured rather than assumed.
    ///
    /// This is NOT a second copy of the implementation; it is the BUG,
    /// written down. Before DYADICSIDE the commit recovered the half-side
    /// as `abs(doc_end - doc_start) / 2`, re-subtracting the anchor that
    /// had just been added to it, and that round trip is not exact away
    /// from a dyadic zoom. Returns the pair (x half-side, y half-side)
    /// the old spelling would have committed; they differ exactly on the
    /// vectors that spelling gets wrong.
    ///
    /// Used two ways: every witness asserts that the mutant's verdict
    /// matches its recorded `discriminating` flag, and the generative
    /// lane refuses a run in which too few of its fresh vectors could
    /// have caught the bug. A checker that cannot fail the bug it was
    /// written for is worth zero, so that is measured continuously.
    ///
    /// IF THE TOOLS' CONSTRAINT ARITHMETIC EVER CHANGES SHAPE, this must
    /// be re-derived or deleted outright — a stale mutant measures
    /// nothing while looking like it measures something. Spelled to
    /// match the YAML step for step, including `0.0 - side` for the
    /// negative branch (the expression language's `0 - max(...)`).
    /// Mirrors Swift `dyadicsideMutant`.
    #[cfg(feature = "web")]
    fn dyadicside_mutant(draw: &ShiftDraw) -> (f64, f64) {
        // doc = (screen - view_offset) / zoom — YamlTool::pointer_event_payload.
        let doc_start_x = (draw.press_x - draw.offset_x) / draw.zoom;
        let doc_start_y = (draw.press_y - draw.offset_y) / draw.zoom;
        let doc_x = (draw.release_x - draw.offset_x) / draw.zoom;
        let doc_y = (draw.release_y - draw.offset_y) / draw.zoom;
        let side = (doc_x - doc_start_x).abs().max((doc_y - doc_start_y).abs());
        let doc_end_x = doc_start_x + if doc_x >= doc_start_x { side } else { 0.0 - side };
        let doc_end_y = doc_start_y + if doc_y >= doc_start_y { side } else { 0.0 - side };
        (
            (doc_end_x - doc_start_x).abs() / 2.0,
            (doc_end_y - doc_start_y).abs() / 2.0,
        )
    }

    /// Would the pre-DYADICSIDE spelling get this vector WRONG?
    #[cfg(feature = "web")]
    fn mutant_is_discriminating(draw: &ShiftDraw) -> bool {
        let (a, b) = dyadicside_mutant(draw);
        a != b
    }

    /// The shared property fixture, parsed once per test.
    #[cfg(feature = "web")]
    fn shift_constrain_fixture() -> serde_json::Value {
        let raw = read_fixture("properties/shift_constrain_square.json");
        serde_json::from_str(&raw)
            .expect("properties/shift_constrain_square.json is not valid JSON")
    }

    /// `(tool id, (field a, field b))` pairs the fixture declares.
    #[cfg(feature = "web")]
    fn shift_constrain_tools(fx: &serde_json::Value) -> Vec<(String, (String, String))> {
        fx["tools"]
            .as_array()
            .expect("property fixture must declare `tools`")
            .iter()
            .map(|t| {
                let fields = t["fields"].as_array().expect("tool entry needs `fields`");
                assert_eq!(fields.len(), 2, "a tool's `fields` names exactly the pair that must be equal");
                (
                    t["tool"].as_str().unwrap().to_string(),
                    (
                        fields[0].as_str().unwrap().to_string(),
                        fields[1].as_str().unwrap().to_string(),
                    ),
                )
            })
            .collect()
    }

    /// The fixture's setup / path / viewport, shared by both lanes.
    #[cfg(feature = "web")]
    fn shift_constrain_env(fx: &serde_json::Value) -> (String, Vec<usize>, (f64, f64)) {
        let setup = fx["setup_svg"].as_str().unwrap().to_string();
        let path: Vec<usize> = fx["element_path"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as usize)
            .collect();
        let viewport = (
            fx["viewport_w"].as_f64().unwrap(),
            fx["viewport_h"].as_f64().unwrap(),
        );
        (setup, path, viewport)
    }

    /// LANE 2 — THE WITNESSES. Every named vector, against every tool,
    /// deterministically, every run.
    ///
    /// Also asserts each witness's recorded `discriminating` flag
    /// against the mutant, so the corpus proves its own teeth: nine of
    /// the eleven vectors here would have caught the DYADICSIDE bug, and
    /// this test says so out loud every run rather than trusting a
    /// comment written the day they were searched for.
    #[cfg(feature = "web")]
    #[test]
    fn shift_constrain_witnesses() {
        let fx = shift_constrain_fixture();
        let (setup, path, viewport) = shift_constrain_env(&fx);
        let tools = shift_constrain_tools(&fx);
        let witnesses = fx["witnesses"].as_array().expect("fixture needs `witnesses`");
        assert!(!witnesses.is_empty(), "the witness corpus must not be empty");

        let mut discriminating = 0usize;
        let mut failures: Vec<String> = Vec::new();

        for w in witnesses {
            let name = w["name"].as_str().unwrap();
            let press = w["press"].as_array().unwrap();
            let release = w["release"].as_array().unwrap();
            let draw = ShiftDraw {
                zoom: w["zoom"].as_f64().unwrap(),
                offset_x: w["view_offset_x"].as_f64().unwrap(),
                offset_y: w["view_offset_y"].as_f64().unwrap(),
                press_x: press[0].as_f64().unwrap(),
                press_y: press[1].as_f64().unwrap(),
                release_x: release[0].as_f64().unwrap(),
                release_y: release[1].as_f64().unwrap(),
            };

            // The witness's claim about its own power, checked.
            let claimed = w["discriminating"].as_bool().unwrap_or_else(|| {
                panic!("witness '{name}' must record `discriminating`")
            });
            let actual = mutant_is_discriminating(&draw);
            assert_eq!(
                actual, claimed,
                "witness '{name}' records discriminating={claimed}, but the \
                 pre-DYADICSIDE mutant says {actual} (mutant halves {:?}). Either \
                 the flag is stale or the mutant no longer models the old spelling.",
                dyadicside_mutant(&draw)
            );
            if actual {
                discriminating += 1;
            }

            for (tool, (fa, fb)) in &tools {
                if let Some(why) =
                    check_shift_constrain(&draw, tool, (fa, fb), &setup, &path, viewport)
                {
                    failures.push(format!("witness '{name}': {why}"));
                }
            }
        }

        assert!(
            discriminating >= 2,
            "the witness corpus has lost its teeth: only {discriminating} of {} \
             vectors would catch the pre-DYADICSIDE spelling",
            witnesses.len()
        );
        assert!(
            failures.is_empty(),
            "the circle invariant failed on {} witness/tool pair(s):\n  {}",
            failures.len(),
            failures.join("\n  ")
        );
    }

    // ---------------------------------------------------------------
    // The seeded input stream. Spelled identically in Swift
    // (`PropertyStream` / `propertySeed` / `shiftDrawSample`) so a seed
    // that goes red in one port replays vector-for-vector in the other
    // — pinned by `stream_pin` in the fixture.
    // ---------------------------------------------------------------

    /// The house LCG (Numerical Recipes constants, as in `boolean.rs`
    /// and `shape_recognize.rs`), on a SplitMix64-finalized seed.
    ///
    /// The finalizer matters: raw LCG states for adjacent seeds differ
    /// by only the multiplier, so `JAS_PROPERTY_SEED=1` and `=2` would
    /// otherwise produce near-identical first draws — a trap for anyone
    /// replaying by hand.
    #[cfg(feature = "web")]
    struct PropertyStream {
        state: u64,
    }

    #[cfg(feature = "web")]
    impl PropertyStream {
        fn new(seed: u64) -> Self {
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
            PropertyStream { state: z ^ (z >> 31) }
        }

        /// Next draw, uniform in [0, 1).
        fn u(&mut self) -> f64 {
            self.state = self.state.wrapping_mul(1664525).wrapping_add(1013904223);
            (self.state >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    #[cfg(feature = "web")]
    fn lerp(lo: f64, hi: f64, u: f64) -> f64 {
        lo + (hi - lo) * u
    }

    /// A signed magnitude in [lo, hi] from ONE draw: the low half of the
    /// unit interval is the negative branch, the high half the positive
    /// one, each rescaled back to [0, 1). Both rescalings are exact in
    /// binary (Sterbenz on `u - 0.5`, and a multiply by 2), so the two
    /// ports cannot disagree about them.
    #[cfg(feature = "web")]
    fn signed_magnitude(u: f64, lo: f64, hi: f64) -> f64 {
        if u < 0.5 {
            -(lo + (hi - lo) * (u * 2.0))
        } else {
            lo + (hi - lo) * ((u - 0.5) * 2.0)
        }
    }

    /// Draw ONE Shift-constrained draw from the stream. Nine values, in
    /// the order the fixture's `_generative_doc` records; both ports
    /// must consume them in that order or the streams diverge.
    ///
    /// The drag is an OFFSET from the press, not an independent second
    /// point, so `drag_min` guarantees the 1-pixel commit guard is
    /// cleared and no rejection sampling is needed — every draw is a
    /// real case. Mirrors Swift `shiftDrawSample`.
    #[cfg(feature = "web")]
    fn shift_draw_sample(st: &mut PropertyStream, cfg: &serde_json::Value) -> ShiftDraw {
        let n = |k: &str| cfg[k].as_f64().unwrap_or_else(|| panic!("generative.{k} must be a number"));
        let zoom = lerp(n("zoom_min"), n("zoom_max"), st.u());
        let offset_x = lerp(n("offset_min"), n("offset_max"), st.u());
        let offset_y = lerp(n("offset_min"), n("offset_max"), st.u());
        let mut press_x = lerp(n("press_min"), n("press_max"), st.u());
        let mut press_y = lerp(n("press_min"), n("press_max"), st.u());
        let mut dx = signed_magnitude(st.u(), n("drag_min"), n("drag_max"));
        let mut dy = signed_magnitude(st.u(), n("drag_min"), n("drag_max"));

        // Axis lock: a pure horizontal or vertical Shift drag takes the
        // other branch (the zero axis has no sign to follow, so it takes
        // the positive one). A continuous generator produces an exact
        // zero with probability zero, so it has to be asked for. At most
        // one axis is zeroed — both would fail the commit guard.
        let axis = st.u();
        let p = n("axis_zero_p");
        if axis < p {
            dy = 0.0;
        } else if axis < 2.0 * p {
            dx = 0.0;
        }

        let mut release_x = press_x + dx;
        let mut release_y = press_y + dy;

        // Quantize lock: real pointer events are usually integral, and
        // integral screen coordinates are a measurably different
        // population (at zoom 0.1, 1/3 and 1.0 they are exact under the
        // old spelling where continuous ones are not). Rounding shaves
        // at most 1 px off the drag, and drag_min is 3, so the commit
        // guard still holds.
        if st.u() < n("quantize_p") {
            press_x = press_x.round();
            press_y = press_y.round();
            release_x = release_x.round();
            release_y = release_y.round();
        }

        ShiftDraw { zoom, offset_x, offset_y, press_x, press_y, release_x, release_y }
    }

    /// The seed for this run: `JAS_PROPERTY_SEED` if the environment
    /// names one, otherwise the nanosecond clock. FRESH EVERY RUN is
    /// the point — the lane exists to see vectors nobody chose.
    /// Mirrors Swift `propertySeed`.
    #[cfg(feature = "web")]
    fn property_seed() -> u64 {
        if let Ok(s) = std::env::var("JAS_PROPERTY_SEED") {
            return s
                .trim()
                .parse::<u64>()
                .unwrap_or_else(|e| panic!("JAS_PROPERTY_SEED={s:?} is not a u64: {e}"));
        }
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x5EED_1234_ABCD_0001)
    }

    /// LANE 3 — THE GENERATIVE LANE. The same checker, on vectors nobody
    /// chose, from a fresh seed every run.
    ///
    /// Three things are asserted, and the second and third are what keep
    /// the lane from rotting into a no-op:
    ///
    ///   * every generated vector satisfies the circle invariant;
    ///   * every generated vector actually COMMITTED an element (the
    ///     count is checked against `cases`), so the guard can never
    ///     quietly swallow the population;
    ///   * at least `min_discriminating` of them are vectors the
    ///     pre-DYADICSIDE spelling would get WRONG, measured live by the
    ///     mutant — the lane's teeth, checked rather than assumed.
    ///
    /// A failure prints the seed. `JAS_PROPERTY_SEED=<that seed>`
    /// replays the run exactly, here or in Swift.
    #[cfg(feature = "web")]
    #[test]
    fn shift_constrain_generative() {
        let fx = shift_constrain_fixture();
        let (setup, path, viewport) = shift_constrain_env(&fx);
        let tools = shift_constrain_tools(&fx);
        let cfg = &fx["generative"];
        let cases = cfg["cases"].as_u64().expect("generative.cases") as usize;
        let min_discriminating =
            cfg["min_discriminating"].as_u64().expect("generative.min_discriminating") as usize;

        // The cross-language pin: both ports must draw the SAME vectors
        // from the same seed, or a seed reported by one is meaningless
        // in the other.
        assert_stream_pin(&fx);

        let seed = property_seed();
        eprintln!(
            "shift_constrain_generative: seed {seed} ({cases} cases x {} tools) — \
             replay with JAS_PROPERTY_SEED={seed}",
            tools.len()
        );

        let mut st = PropertyStream::new(seed);
        let mut discriminating = 0usize;
        let mut committed = 0usize;
        let mut failures: Vec<String> = Vec::new();

        for i in 0..cases {
            let draw = shift_draw_sample(&mut st, cfg);
            if mutant_is_discriminating(&draw) {
                discriminating += 1;
            }
            for (tool, (fa, fb)) in &tools {
                match check_shift_constrain(&draw, tool, (fa, fb), &setup, &path, viewport) {
                    None => committed += 1,
                    Some(why) => {
                        // Cap the report: the first handful shows the
                        // shape, and the seed reproduces the rest.
                        if failures.len() < 8 {
                            failures.push(format!("case {i}: {why}"));
                        }
                    }
                }
            }
        }

        assert!(
            failures.is_empty(),
            "seed {seed}: the circle invariant failed on generated vectors \
             (showing up to 8):\n  {}\nReplay with JAS_PROPERTY_SEED={seed}",
            failures.join("\n  ")
        );
        // Reached only when nothing failed, so every check committed.
        assert_eq!(
            committed,
            cases * tools.len(),
            "seed {seed}: only {committed} of {} generated draws committed an \
             element — the generator has drifted below the 1-pixel commit guard \
             and is asserting nothing",
            cases * tools.len()
        );
        assert!(
            discriminating >= min_discriminating,
            "seed {seed}: only {discriminating} of {cases} generated vectors would \
             catch the pre-DYADICSIDE spelling (floor {min_discriminating}). The \
             generator has been narrowed or broken; a lane that cannot fail the bug \
             it was written for is worth zero."
        );
        // Report the teeth on the SUCCESS path too. A floor that is only
        // read when it trips hides a slow slide toward it; this number
        // is the one to watch if the generator is ever retuned.
        eprintln!(
            "shift_constrain_generative: {discriminating}/{cases} generated vectors \
             discriminate the pre-DYADICSIDE spelling (floor {min_discriminating})"
        );
    }

    /// One pinned double, read as an IEEE-754 bit pattern in hex.
    ///
    /// NOT `as_f64()` on a decimal literal, and the reason is measured:
    /// serde_json 1.0.149 with default features (what this crate builds
    /// today) mis-parses 21397 of 199903 SHORTEST-ROUND-TRIP f64
    /// literals by exactly 1 ulp — 10.7%. Rust's own `str::parse`,
    /// Swift's `Double(String)` and Swift's JSONSerialization all read
    /// the same literals correctly, so the error is one-sided and
    /// invisible from the Swift arm. A decimal pin here would therefore
    /// not be a shared value at all, and a bit-exactness gate built on
    /// one would report phantom reds and phantom greens with equal
    /// confidence. See the fixture's `_stream_pin_doc`.
    #[cfg(feature = "web")]
    fn pinned_f64(v: &serde_json::Value) -> f64 {
        let s = v
            .as_str()
            .unwrap_or_else(|| panic!("stream_pin values are hex bit-pattern strings, got {v}"));
        let hex = s.strip_prefix("0x").unwrap_or(s);
        f64::from_bits(
            u64::from_str_radix(hex, 16)
                .unwrap_or_else(|e| panic!("stream_pin value {s:?} is not hex: {e}")),
        )
    }

    /// Both ports draw the same vectors from the same seed. Compares the
    /// first few cases of a FIXED seed against bit-pattern pins,
    /// `==` on doubles. Mirrors Swift `assertStreamPin`.
    #[cfg(feature = "web")]
    fn assert_stream_pin(fx: &serde_json::Value) {
        let pin = &fx["stream_pin"];
        let seed = pin["seed"].as_u64().expect("stream_pin.seed");
        let cfg = &fx["generative"];
        let mut st = PropertyStream::new(seed);
        for (i, want) in pin["cases"].as_array().unwrap().iter().enumerate() {
            let got = shift_draw_sample(&mut st, cfg);
            let press = want["press"].as_array().unwrap();
            let release = want["release"].as_array().unwrap();
            let expect: [(&str, f64, f64); 7] = [
                ("zoom", got.zoom, pinned_f64(&want["zoom"])),
                ("view_offset_x", got.offset_x, pinned_f64(&want["view_offset_x"])),
                ("view_offset_y", got.offset_y, pinned_f64(&want["view_offset_y"])),
                ("press_x", got.press_x, pinned_f64(&press[0])),
                ("press_y", got.press_y, pinned_f64(&press[1])),
                ("release_x", got.release_x, pinned_f64(&release[0])),
                ("release_y", got.release_y, pinned_f64(&release[1])),
            ];
            for (field, g, w) in expect {
                assert!(
                    g == w,
                    "stream_pin seed {seed} case {i}: {field} is {g:?} (bits {:#018x}), \
                     expected EXACTLY {w:?} (bits {:#018x}). The two ports are no longer \
                     fuzzing the same space, so every seed exchanged between them is \
                     meaningless.",
                    g.to_bits(),
                    w.to_bits()
                );
            }
        }
    }

    // ===============================================================
    // ALT-COPY drag gesture: ONE undo step (regression for the
    // "Ctrl+Z reverts the copy to the option-press position but does
    // not remove it" bug). The Selection tool's alt-drag-copy lays a
    // `copy_selection` op mid-gesture, and its post-copy moves once landed as
    // a SEPARATE undo step. The whole
    // select->drag->alt->move->release gesture must be exactly ONE
    // undo step: one Ctrl+Z restores the pre-gesture document
    // (original in place, copy gone). Drives the production CanvasTool
    // seam via `run_gesture_model`, then asserts undo on the Model.
    // ---------------------------------------------------------------

    /// Dump the journal (head + per-txn name/verbs) for diagnosis.
    fn dump_journal(label: &str, model: &Model) {
        eprintln!("--- {label}: journal_head={} len={} can_undo={}",
            model.journal_head(), model.journal().len(), model.can_undo());
        for (i, t) in model.journal().iter().enumerate() {
            let ops: Vec<String> = t.ops.iter()
                .map(|o| format!("{}{:?}{}", o.op, o.targets,
                    o.params.get("dx").and_then(|v| v.as_f64())
                        .map(|dx| format!("@dx={dx}")).unwrap_or_default()))
                .collect();
            eprintln!("    [{i}] name={:?} ops={:?}", t.name, ops);
        }
    }

    #[cfg(feature = "web")]
    /// PATH B — Alt pressed MID-drag (the user's exact gesture): drag
    /// the original, then hold Option, then keep dragging the copy,
    /// then release. Must collapse to ONE undo step.
    /// Oracle for the alt-copy undo tests: the document the gesture must undo
    /// back to — rect[0,0] selected, both originals in place, NO copy. Captured
    /// by driving ONLY the selecting press (which selects but commits nothing),
    /// so it includes the post-select selection that the first-move snapshot
    /// captured. (NOT the fresh import, whose selection is empty.)
    fn before_drag_oracle() -> String {
        document_to_test_json(run_gesture_model(&serde_json::json!({
            "setup_svg": "two_rects.svg",
            "tool": "selection",
            "events": [ { "kind": "press", "x": 36, "y": 36 } ]
        })).document())
    }

    #[cfg(feature = "web")]
    #[test]
    fn gesture_alt_mid_drag_copy_is_one_undo_step() {
        // two_rects.svg: rect[0] spans doc 0..72; press (36,36) hits its center.
        let before_drag = before_drag_oracle();

        let tc = serde_json::json!({
            "setup_svg": "two_rects.svg",
            "tool": "selection",
            "events": [
                { "kind": "press",   "x": 36, "y": 36 },
                { "kind": "move",    "x": 50, "y": 36, "dragging": true },
                { "kind": "move",    "x": 60, "y": 36, "dragging": true },
                { "kind": "move",    "x": 60, "y": 36, "dragging": true, "alt": true },
                { "kind": "move",    "x": 80, "y": 36, "dragging": true, "alt": true },
                { "kind": "release", "x": 80, "y": 36, "alt": true }
            ]
        });

        let mut model = run_gesture_model(&tc);
        dump_journal("PATH B after gesture", &model);

        let after = document_to_test_json(model.document());
        assert_ne!(after, before_drag, "the alt-drag must have produced a copy");
        assert!(model.can_undo(), "the gesture committed an undoable transaction");
        assert_eq!(model.journal_head(), 1,
            "select->drag->alt->move->release must be exactly ONE undo step");
        assert_eq!(model.journal().last().and_then(|t| t.ops.last()).map(|o| o.op.as_str()),
            Some("copy_selection"), "the single undo step is the copy");

        model.undo();
        dump_journal("PATH B after 1 undo", &model);
        assert_eq!(document_to_test_json(model.document()), before_drag,
            "one undo must restore the original and remove the copy");
        assert!(!model.can_undo(),
            "after one undo the journal cursor is back at the origin (lock-step)");
        assert_eq!(model.journal_head(), 0, "cursor back at origin");
    }

    #[cfg(feature = "web")]
    /// PATH A — Alt held AT press (drag-to-duplicate from the start).
    #[test]
    fn gesture_alt_at_press_copy_is_one_undo_step() {
        let before_drag = before_drag_oracle();

        let tc = serde_json::json!({
            "setup_svg": "two_rects.svg",
            "tool": "selection",
            "events": [
                { "kind": "press",   "x": 36, "y": 36, "alt": true },
                { "kind": "move",    "x": 50, "y": 36, "dragging": true, "alt": true },
                { "kind": "move",    "x": 60, "y": 36, "dragging": true, "alt": true },
                { "kind": "move",    "x": 80, "y": 36, "dragging": true, "alt": true },
                { "kind": "release", "x": 80, "y": 36, "alt": true }
            ]
        });

        let mut model = run_gesture_model(&tc);
        dump_journal("PATH A after gesture", &model);

        let after = document_to_test_json(model.document());
        assert_ne!(after, before_drag, "the alt-drag must have produced a copy");
        assert!(model.can_undo(), "the gesture committed an undoable transaction");
        assert_eq!(model.journal_head(), 1,
            "alt-at-press drag-to-duplicate must be exactly ONE undo step");
        assert_eq!(model.journal().last().and_then(|t| t.ops.last()).map(|o| o.op.as_str()),
            Some("copy_selection"), "the single undo step is the copy");

        model.undo();
        dump_journal("PATH A after 1 undo", &model);
        assert_eq!(document_to_test_json(model.document()), before_drag,
            "one undo must restore the original and remove the copy");
        assert!(!model.can_undo(), "lock-step: cursor back at origin");
    }

    // ===============================================================
    // ACTION corpus (TESTING_STRATEGY.md §5 rec 2)
    // ---------------------------------------------------------------
    // Sibling to the GESTURE corpus above and the OPERATIONS corpus.
    // Where the gesture corpus drives the canvas-tool seam (press /
    // move / release) and the operation corpus drives op_apply, this
    // corpus drives the ACTION seam: the panel/menu/dialog `action`
    // verbs the UI dispatches, which RESOLVE to ops/effects.
    //
    // Production seam: `dispatch_action(action, params, &mut AppState)`
    // (interpreter/renderer.rs) — the GENERIC action dispatcher the
    // live UI calls for every menu item, panel button, and dialog
    // confirm. It merges the action spec's param defaults, builds the
    // AppState eval context, and runs the action's `effects` through
    // `run_yaml_effects_named` (which threads the action verb as the
    // transaction name). We drive THAT path, not a test-only shortcut,
    // so passing here proves the real production route.
    //
    // Fixture format (test_fixtures/actions/<name>.json) — a JSON
    // array of cases, each:
    //   {
    //     "name":        "<case id>",
    //     "setup_svg":   "<file under test_fixtures/svg/>",
    //     "actions":     [ {"action": "<action_id>",
    //                       "params": { <resolved params> }}, ... ],
    //     "expected_json": "<file under test_fixtures/actions/>"
    //   }
    // Each entry in `actions` is dispatched in order through the
    // production `dispatch_action`. The final document is serialized
    // with `document_to_test_json` and compared to the pinned golden
    // — identical to the gesture corpus's assertion shape.
    //
    // SELECTION SETUP: an action that operates on the selection (e.g.
    // a transform confirm) needs the element selected first. Express
    // that as a LEADING action in the `actions` list — a `select_*`
    // verb the UI itself dispatches — so the whole setup stays on the
    // production dispatch path and inside the journaled-state model
    // (selection is serialized Document state, OP_LOG.md §7). The
    // first seeded case (`toggle_all_layers_visibility`) needs no
    // selection: it folds over ALL top-level layers, so its `actions`
    // list is a single verb with empty params.
    //
    // TRANSACTION BRACKETING: actions self-bracket. A document-
    // mutating action opens its undo transaction via the `snapshot`
    // effect and `run_yaml_effects_named` commits it once at the end
    // (naming it with the action verb). So — exactly like the gesture
    // runner, and UNLIKE the operation runner which owns the bracket —
    // the action runner does NOT wrap dispatch in begin_txn/commit_txn.
    // ===============================================================

    /// The list of action fixture files under `test_fixtures/actions/`.
    /// Inc-1 (foundation) seeds the simplest faithful document-affecting
    /// action: the layers-panel "toggle all layers visibility" verb,
    /// which the existing `toggle_all_layers_visibility_*` unit tests in
    /// renderer.rs already exercise through this same `dispatch_action`
    /// path (the "eye-demo" template §5 calls out).
    const ACTION_FIXTURES: &[&str] = &[
        "toggle_all_layers_visibility.json",
        "toggle_all_layers_lock.json",
        "toggle_all_layers_outline.json",
        // S4 second-branch coverage: each toggle_all_layers_* verb branches on
        // the CURRENT uniform state (any-visible->invisible vs all-invisible->
        // preview, etc.). No setup SVG here says either, so the
        // second branch is reached by dispatching the SAME verb twice — the
        // first call establishes the uniform state on the production path, the
        // second exercises the branch the single-toggle fixtures above cannot.
        // (These branches were reference-only pins in workspace/tests/phase3/
        // until these fixtures; the single-toggle fixtures keep the
        // global-no-op trap covered since a no-op dispatcher reds them.)
        "toggle_all_layers_visibility_all_invisible.json",
        "toggle_all_layers_lock_all_locked.json",
        "toggle_all_layers_outline_all_outline.json",
        "new_layer.json",
        "make_compound_shape.json",
        "align.json",
        "boolean.json",
        "new_artboard.json",
        "new_symbol.json",
        "place_instance.json",
        "symbols_panel_actions.json",
        "outline_stroke_actions.json",
        "place_concept_instance.json",
        // set_concept_param, held to place_concept_instance's golden.
        "concept_param_actions.json",
        // promote_to_concept, held to the fitter corpus's answer.
        "promote_concept_actions.json",
        // Object / Edit menu model-pure verbs (select_all, group, ungroup,
        // ungroup_all, lock, hide_selection, make_instance). These are
        // bespoke-native: their actions.yaml entries are `log` stubs (the
        // real behavior lives in menu_bar.rs's dispatch), so the generic
        // dispatch_action would no-op them. The corpus runner intercepts each
        // verb and routes it to the SAME headless Controller mutation the menu
        // invokes (see run_action_model). Mirrors the Python
        // _MENU_NATIVE_HANDLERS intercept.
        "menu_object_ops.json",
        // CPTRIAGE: the fill_stroke None verbs. The FIRST cases to carry an
        // `expected_panel_state` block — the document golden alone cannot see
        // the defect these were written for (a None that the panel-render
        // state reader never republished, so the Color panel's guards kept
        // reading the old colour). See `assert_action_panel_state`.
        "fill_stroke_none.json",
        // The Gradient button, held to the op layer's own goldens.
        "fill_type_actions.json",
        // The Symbols orphan dialog's Delete, held to new_symbol's golden.
        "symbol_delete_actions.json",
        // The YAML window verbs (design "the YAML window verbs run on the
        // layout-op runtime"): each seeds a pane layout and pins the layout
        // it leaves (`expected_layout`), held to goldens the layout ops made.
        "window_actions.json",
        "state_actions.json",
        // COLORTIERS: the action-dispatch `state` scope is SELECTION-AWARE.
        // `set_fill_type_solid` on a stroke-only SELECTION must read that
        // selection's None and paint it; Rust's `build_appstate_ctx` used to
        // read the app default alone, so the click was a silent no-op there
        // and painted in Swift. The second case pins the Mixed outcome (the
        // declared default stands — absent is not null).
        "fill_stroke_action_scope.json",
        // VIEWSEED: the FIRST fixtures anywhere in test_fixtures/ that set
        // zoom_level / view_offset. Every other case runs at the identity
        // view, where screen↔doc conversion is algebraically the identity and
        // so cannot fail (CORPUS_CENSUS.md §5.7). These cases seed a
        // non-identity view via `view` and assert the resulting view triple
        // via `expected_view` — a fact NO document golden can see, because
        // view state is not document content.
        "view_state.json",
        // LAYERSTRUCT R1 (transcripts/LAYER_STRUCTURE.md §3): group always
        // flattens. Before R1 a selection whose members did not share one
        // parent was a silent no-op in BOTH ports, and NO fixture anywhere
        // grouped across parents — so the defect and then the ruling arrived
        // unwatched. These cases cross two layers, two sibling groups, a
        // layer and a nested group, and pin the frontmost z-slot placement
        // that `actions.yaml` §group always specified but neither port
        // implemented. The contiguous same-parent case stays pinned by
        // `menu_group_two_rects` in menu_object_ops.json, which R1 must leave
        // byte-identical.
        "group_flatten.json",
        // YAML coverage census (2026-10-10): the Stroke panel cap, join and
        // a dashed toggle, dispatched with a stroked rect selected.
        "stroke_actions.json",
        "brush_actions.json",
        "transform_options_actions.json",
        "options_confirm_actions.json",
        // YAML coverage census (2026-10-11): the Artboards panel verbs, each after an
        // artboards_panel_select, which is itself a verb with no other case.
        "artboard_actions.json",
        // YAML coverage census (2026-10-11): the Layers-panel selection verbs, with
        // each case's layers_panel_selection standing in for the native row click.
        "layer_actions.json",
        // YAML coverage census (2026-10-11): Release / Expand Compound Shape, Repeat,
        // and the Layers panel's Collect in New Layer and Flatten Artwork.
        "compound_layer_actions.json",
        // YAML coverage census (2026-10-11): the Stroke panel alignment, profile and
        // arrow verbs, pinning the panel-render state beside the document.
        "stroke_profile_actions.json",
        // YAML coverage census (2026-10-11): the fill/stroke colour verbs, each after a
        // select_all, pinning the panel-render state as well as the document.
        "color_actions.json",
        // YAML coverage census (2026-10-12): verbs that write a panel's own state,
        // witnessed by `expected_panel_scope` (or `expected_panel_state`).
        "panel_scope_actions.json",
        // LOCKINHERIT (transcripts/LAYER_STRUCTURE.md §13): Select All and
        // inherited lock. `actions.yaml` §select_all always said "locked
        // objects are excluded" without saying WHOSE flag, and the two ports
        // answered differently — Rust's hand-rolled loop never checked the
        // LAYER's, so Select All swept up a locked layer's whole contents while
        // Swift skipped it. Deliberately groupless in the open layer: Select
        // All's group-expansion difference (SCOPE-effective-locked.md D2 / Q2)
        // is UNRULED and would red here for a reason that is not about lock.
        "lock_inheritance_actions.json",
        // NUDGE (council 10-22 ledger, the helm's ruling on flask STATUS 522):
        // the arrow keys move the selection 1 pt, or 10 pt with Shift, through
        // the SAME doc.translate_selection a Selection-tool drag runs. The
        // off-axis case is a nudge of the SECOND rect, so a mover that ignores
        // the selection or swaps dx/dy reds; nothing selected changes nothing.
        "nudge_actions.json",
    ];

    #[cfg(feature = "web")]
    /// Run an action fixture and return the resulting `AppState`.
    /// Resolves the fixture's `setup_svg` file reference, then delegates
    /// to the SHARED corpus replay path
    /// (`recorder::replay::run_action_case`) — the same code the
    /// recorder's record-stop fidelity check and the `corpus_replay` bin
    /// run (real `dispatch_action` dispatch, deterministic id source,
    /// selection seeding, menu-native intercepts), so corpus replay and
    /// recording verification can never drift apart.
    fn run_action_model(tc: &serde_json::Value) -> crate::workspace::app_state::AppState {
        let setup_svg = read_fixture(&format!("svg/{}", tc["setup_svg"].as_str().unwrap()));
        crate::recorder::replay::run_action_case(tc, &setup_svg)
    }

    #[cfg(feature = "web")]
    /// [`run_action_model`], also returning the effects the run deferred to
    /// the UI (`open_dialog` / `close_dialog`), for `expected_dialog`.
    fn run_action_model_deferred(
        tc: &serde_json::Value,
    ) -> (crate::workspace::app_state::AppState, Vec<serde_json::Value>) {
        let setup_svg = read_fixture(&format!("svg/{}", tc["setup_svg"].as_str().unwrap()));
        // `setup_layout` names a layout golden; the replay takes its JSON.
        let mut tc = tc.clone();
        if let Some(f) = tc.get("setup_layout").and_then(|v| v.as_str()).map(str::to_string) {
            let layout = read_fixture(&format!("expected/{}", f));
            tc["setup_layout_json"] = serde_json::Value::String(layout.trim().to_string());
        }
        crate::recorder::replay::run_action_case_deferred(&tc, &setup_svg)
    }

    #[cfg(feature = "web")]
    /// OPTIONAL: `expected_layout`, a `workspace_operations/` golden the
    /// action's `workspace_layout` must equal. The window verbs move panes,
    /// not the document, so the document golden alone would pass a no-op.
    fn assert_action_layout(tc: &serde_json::Value, st: &crate::workspace::app_state::AppState) {
        let Some(f) = tc.get("expected_layout").and_then(|v| v.as_str()) else { return };
        let name = tc["name"].as_str().unwrap();
        let expected = read_fixture(&format!("workspace_operations/{}", f));
        let actual = crate::workspace::test_json::workspace_to_test_json(&st.workspace_layout);
        if actual != expected.trim() {
            eprintln!("=== EXPECTED LAYOUT ({}) ===\n{}\n=== ACTUAL ===\n{}", name, expected.trim(), actual);
            panic!("Action test '{}': the layout it left is not {}", name, f);
        }
    }

    #[cfg(feature = "web")]
    /// Serialize the document the action sequence produced (mirrors
    /// `run_gesture_test`).
    fn run_action_test(tc: &serde_json::Value) -> String {
        let st = run_action_model(tc);
        document_to_test_json(st.tabs[st.active_tab].model.document())
    }

    #[cfg(feature = "web")]
    /// OPTIONAL second assertion: `expected_panel_state`.
    ///
    /// The document is not the only thing an action moves. A `fill_stroke`
    /// verb writes an APP-LEVEL fact, and every panel that reads it back
    /// does so through the port's panel-render state reader — Rust's
    /// `build_live_state_map`, Swift's `buildLiveStateMap`. Those readers
    /// are native per-port code that no document golden touches, and they
    /// drifted: `set_fill_none` cleared the fill in both ports while the
    /// Rust reader kept publishing the workspace default `#ffffff`
    /// (CPTRIAGE), so `color.yaml`'s fifteen slider `disabled` guards, the
    /// hex field, the colour bar and Invert / Complement all read a colour
    /// that was no longer there and NOTHING a user could see moved.
    ///
    /// So a case may pin the state scope the panels actually render
    /// against. The block is a SUBSET assertion — name only the keys under
    /// test — and `null` is a real expectation, not "absent": publishing
    /// Null is the whole point, because the map starts from the workspace
    /// defaults and an omitted key leaves the default standing.
    ///
    /// Cases without the block are unaffected. Mirrors Swift's
    /// `assertActionPanelState`.
    fn assert_action_panel_state(
        tc: &serde_json::Value, st: &crate::workspace::app_state::AppState,
    ) {
        let Some(expected) = tc.get("expected_panel_state").and_then(|v| v.as_object())
        else { return };
        let name = tc["name"].as_str().unwrap();
        let live = crate::workspace::dock_panel::build_live_state_map(st);
        for (key, want) in expected {
            // ABSENT is not NULL, and the docstring above says so: the reader
            // must PUBLISH the key. Asserting presence separately is what lets
            // a `null` expectation catch the regression it was written for — a
            // port that stops seeding / overlaying and omits the key instead.
            // Coalescing the two would read that omission as a published null.
            assert!(
                live.contains_key(key),
                "Action test '{}': the panel-render state map has no key {:?} \
                 at all. The corpus pins its VALUE, so the key must be \
                 published — an absent key leaves whatever the caller had \
                 (here the workspace default) standing.",
                name, key,
            );
            let got = &live[key];
            assert_eq!(
                got, want,
                "Action test '{}': panel-render state.{} is {} but the corpus \
                 pins {}. The panels read this map, so a wrong value here is a \
                 control that renders against a fact the action already changed.",
                name, key, got, want,
            );
        }
    }

    #[cfg(feature = "web")]
    /// OPTIONAL third assertion: `expected_view`.
    ///
    /// View state — `zoom_level`, `view_offset_x`, `view_offset_y` — is
    /// NOT document content, so `document_to_test_json` cannot see it and
    /// no golden in this corpus constrained it before VIEWSEED. Combined
    /// with the case's `view` seed this is the whole point of the
    /// view-state family: run the action off the identity view and pin
    /// the triple the view effects produce.
    ///
    /// The comparison is EXACT (`==` on f64). Both ports evaluate the same
    /// IEEE-754 double operations on the same inputs, and the fixture
    /// literals are shortest-round-trip forms, so any difference is a real
    /// divergence and not a formatting artifact. Cases without the block
    /// are unaffected. Mirrors Swift's `assertActionView`.
    fn assert_action_view(
        tc: &serde_json::Value, st: &crate::workspace::app_state::AppState,
    ) {
        // Read the triple straight off the Model the run produced: view
        // state is NOT document content, so the golden cannot carry it.
        assert_view_triple(tc, &st.tabs[st.active_tab].model);
    }

    #[cfg(feature = "web")]
    /// The `expected_view` check itself, shared by the action corpus and the
    /// gesture corpus (the Hand and Zoom tools change only the view, so a
    /// document golden cannot witness them). Mirrors Swift `assertActionView`.
    fn assert_view_triple(tc: &serde_json::Value, model: &Model) {
        let Some(expected) = tc.get("expected_view").and_then(|v| v.as_object())
        else { return };
        let name = tc["name"].as_str().unwrap();
        let (zoom, offx, offy) =
            (model.zoom_level, model.view_offset_x, model.view_offset_y);
        for (key, want) in expected {
            let want = want.as_f64().unwrap_or_else(|| {
                panic!("Action test '{}': expected_view.{} is not a number", name, key)
            });
            let got = match key.as_str() {
                "zoom_level" => zoom,
                "view_offset_x" => offx,
                "view_offset_y" => offy,
                other => panic!(
                    "Action test '{}': expected_view names {:?}, which is not part \
                     of the view triple (zoom_level / view_offset_x / view_offset_y)",
                    name, other,
                ),
            };
            assert_eq!(
                got, want,
                "Action test '{}': view state {} is {} but the corpus pins {}. \
                 The view transform decides which region of the document the \
                 user is looking at and how every screen coordinate converts, \
                 so a wrong value here is a canvas that shows the wrong thing.",
                name, key, got, want,
            );
        }
    }

    #[cfg(feature = "web")]
    /// Mirror of `assert_gesture_test`: replay the action sequence and
    /// compare the canonical document JSON against the pinned golden,
    /// dumping EXPECTED/ACTUAL on mismatch. Then apply the case's optional
    /// `expected_panel_state` and `expected_view` blocks.
    fn assert_action_test(tc: &serde_json::Value) {
        let name = tc["name"].as_str().unwrap();
        let expected_file = tc["expected_json"].as_str().unwrap();
        let expected = read_fixture(&format!("actions/{}", expected_file));
        let expected = expected.trim();
        let (mut st, deferred) = run_action_model_deferred(tc);
        let actual = document_to_test_json(st.tabs[st.active_tab].model.document());

        if actual != expected {
            eprintln!("=== EXPECTED ({}) ===", name);
            eprintln!("{}", expected);
            eprintln!("=== ACTUAL ({}) ===", name);
            eprintln!("{}", actual);
            panic!("Action test '{}' failed: canonical JSON mismatch", name);
        }
        assert_action_panel_state(tc, &st);
        assert_action_panel_scope(tc, &st);
        assert_action_view(tc, &st);
        assert_action_dialog(tc, &st, &deferred);
        assert_action_layout(tc, &st);
        assert_action_can_undo(tc, &st);
        assert_action_can_redo(tc, &st);
        assert_action_undo_steps(tc, &mut st);
    }

    #[cfg(feature = "web")]
    /// OPTIONAL assertion: `expected_can_undo` (a bool), whether the active
    /// tab's model has an undo step after the case's actions. The document
    /// and the panel scope cannot see the undo stack, so a no-op that left an
    /// undo step (Undo then consumes a keystroke and changes nothing) would
    /// pass every other block (row 223). No port does today: two guards each
    /// prevent it (the action's `if` never opens a transaction, and a
    /// transaction with no net change is dropped, OP_LOG.md §5). Either alone
    /// hides the other, so the key reds only when both are removed (driven on
    /// Swift 11-23). Mirrors Swift's `assertActionCanUndo`.
    fn assert_action_can_undo(
        tc: &serde_json::Value, st: &crate::workspace::app_state::AppState,
    ) {
        let Some(want) = tc.get("expected_can_undo") else { return };
        let name = tc["name"].as_str().unwrap();
        let want = want.as_bool().unwrap_or_else(|| {
            panic!("Action test '{name}': expected_can_undo is not a bool: {want}")
        });
        let got = st.tabs[st.active_tab].model.can_undo();
        assert_eq!(
            got, want,
            "Action test '{name}': can_undo is {got} but the corpus pins {want}"
        );
    }

    /// OPTIONAL assertion, the last one, for it undoes them:
    /// `expected_undo_steps`, how many undo steps the case's actions left. An
    /// action of several writes is one step. Mirrors Swift's `assertActionTest`.
    #[cfg(feature = "web")]
    fn assert_action_undo_steps(tc: &serde_json::Value, st: &mut crate::workspace::app_state::AppState) {
        let Some(want) = tc.get("expected_undo_steps") else { return };
        let got = drain_undo(&mut st.tabs[st.active_tab].model);
        assert_eq!(Some(got), want.as_u64(), "Action test '{}': undo steps", tc["name"]);
    }

    #[cfg(feature = "web")]
    /// OPTIONAL assertion: `expected_can_redo` (a bool), whether the active
    /// tab's model has a redo step after the case's actions. An undo returns
    /// the document to a golden a no-op would also match, so without this key
    /// an undo that dropped its step instead of moving it to the redo stack
    /// would pass (row 229). Mirrors Swift's `assertActionCanRedo`.
    fn assert_action_can_redo(
        tc: &serde_json::Value, st: &crate::workspace::app_state::AppState,
    ) {
        let Some(want) = tc.get("expected_can_redo") else { return };
        let name = tc["name"].as_str().unwrap();
        let want = want.as_bool().unwrap_or_else(|| {
            panic!("Action test '{name}': expected_can_redo is not a bool: {want}")
        });
        let got = st.tabs[st.active_tab].model.can_redo();
        assert_eq!(
            got, want,
            "Action test '{name}': can_redo is {got} but the corpus pins {want}"
        );
    }

    /// JSON equality with ONE number type, as JSON and the reference have it:
    /// `72` equals `72.0`, while `true` stays apart from `1`. serde_json's own
    /// `==` keeps an integer apart from a float, so a dialog value that the
    /// evaluator made integral (`72`) failed against the corpus's `72.0`.
    // Its callers are `assert_action_dialog` (`web`-gated) and the engine's
    // dialog door (`ffi.rs`, every build), so the native lane uses it too.
    pub(crate) fn json_value_eq(a: &serde_json::Value, b: &serde_json::Value) -> bool {
        use serde_json::Value as V;
        match (a, b) {
            (V::Number(x), V::Number(y)) => x.as_f64() == y.as_f64(),
            (V::Array(x), V::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_value_eq(p, q))
            }
            (V::Object(x), V::Object(y)) => {
                x.len() == y.len()
                    && x.iter().all(|(k, p)| y.get(k).is_some_and(|q| json_value_eq(p, q)))
            }
            _ => a == b,
        }
    }

    #[test]
    fn json_value_eq_has_one_number_type_and_keeps_booleans_apart() {
        use serde_json::json;
        assert!(json_value_eq(&json!(72), &json!(72.0)));
        assert!(json_value_eq(&json!({"a": [1, 2.5]}), &json!({"a": [1.0, 2.5]})));
        assert!(!json_value_eq(&json!(1), &json!(true)));
        assert!(!json_value_eq(&json!(0.0), &json!(false)));
        assert!(!json_value_eq(&json!(72), &json!(72.5)));
        assert!(!json_value_eq(&json!({"a": 1}), &json!({"a": 1, "b": 2})));
    }

    #[cfg(feature = "web")]
    /// OPTIONAL assertion: `expected_dialog`, `{"id", "params": {..},
    /// "state": {..}}`, the dialog the action OPENS. `params` and `state` are
    /// SUBSETS: name only the keys under test. Rust's `dispatch_action`
    /// DEFERS `open_dialog` to the UI, so the dialog is opened here exactly as
    /// the web opens a deferred one (`renderer.rs`, the deferred-dialog loop):
    /// the LAST `open_dialog` the run deferred, through
    /// `dialog_state::build_dialog_state` with `build_live_state_map` and
    /// `build_dialog_outer_scope`. Swift opens into its store, and its
    /// `assertActionDialog` reads it there. Census lever 2: before this block
    /// no case could see a dialog at all.
    fn assert_action_dialog(
        tc: &serde_json::Value,
        st: &crate::workspace::app_state::AppState,
        deferred: &[serde_json::Value],
    ) {
        let Some(expected) = tc.get("expected_dialog").and_then(|v| v.as_object()) else { return };
        let name = tc["name"].as_str().unwrap();
        let od = deferred.iter().rev().find_map(|e| e.get("open_dialog")).unwrap_or_else(|| {
            panic!("Action test '{name}': expected_dialog, but the run deferred no open_dialog: {deferred:?}")
        });
        let id = od.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let raw = od.get("params").and_then(|p| p.as_object()).cloned().unwrap_or_default();
        let outer = crate::interpreter::renderer::build_dialog_outer_scope(st);
        let ds = crate::interpreter::dialog_state::build_dialog_state(
            id,
            &raw,
            &crate::workspace::dock_panel::build_live_state_map(st),
            &outer,
        )
        .unwrap_or_else(|| panic!("Action test '{name}': the workspace defines no dialog {id:?}"));
        assert_eq!(serde_json::json!(ds.id), expected["id"], "Action test '{name}': the dialog opened");
        // `state` is the dialog namespace a widget reads: stored values plus
        // every derived (`get`) key, as the reference's `eval_context` builds it.
        let params: std::collections::HashMap<String, serde_json::Value> = ds.params.clone();
        let state: std::collections::HashMap<String, serde_json::Value> =
            ds.eval_context_with_outer(Some(&outer)).into_iter().collect();
        for (section, got) in [("params", &params), ("state", &state)] {
            let Some(want) = expected.get(section).and_then(|v| v.as_object()) else { continue };
            for (key, value) in want {
                // ABSENT is not NULL: the key must be there for a null to pass.
                let Some(have) = got.get(key) else {
                    panic!("Action test '{name}': the opened dialog's {section} has no key {key:?}: {got:?}")
                };
                assert!(
                    json_value_eq(have, value),
                    "Action test '{name}': dialog {section}.{key} is {have} but the corpus pins {value}"
                );
            }
        }
    }

    #[cfg(feature = "web")]
    /// OPTIONAL assertion: `expected_panel_scope`, `{<panel content id>:
    /// {<key>: <value>}}`, a SUBSET of the `panel.*` scope that panel renders
    /// against. A verb that writes only a panel's own state (a view mode, a
    /// thumbnail size, a search query, a type filter) moves neither the
    /// document nor `state.*`, so before this block no case could see it (the
    /// YAML coverage census, 2026-10-12). The scope is read where the panel
    /// reads it: `panel_menu_ctx`, which layers the declared defaults, the
    /// generic per-panel table and the typed `AppState` slots. Mirrors Swift
    /// `assertActionPanelScope`.
    fn assert_action_panel_scope(
        tc: &serde_json::Value, st: &crate::workspace::app_state::AppState,
    ) {
        let Some(expected) = tc.get("expected_panel_scope").and_then(|v| v.as_object())
        else { return };
        let name = tc["name"].as_str().unwrap();
        for (panel, keys) in expected {
            let ctx = crate::panels::panel_menu::panel_menu_ctx(panel, st);
            let scope = &ctx["panel"];
            for (key, want) in keys.as_object().expect("expected_panel_scope.<panel> is an object") {
                assert!(
                    scope.get(key).is_some(),
                    "Action test '{name}': panel {panel} has no key {key:?} in its scope at all"
                );
                assert!(
                    json_value_eq(&scope[key], want),
                    "Action test '{name}': panel {panel}.{key} is {} but the corpus pins {want}",
                    scope[key]
                );
            }
        }
    }

    #[cfg(feature = "web")]
    #[test]
    fn action_corpus() {
        for fixture in ACTION_FIXTURES {
            let json_str = read_fixture(&format!("actions/{}", fixture));
            let tests: serde_json::Value = serde_json::from_str(&json_str)
                .unwrap_or_else(|e| panic!("action fixture {} is not valid JSON: {}", fixture, e));
            for tc in tests.as_array().unwrap() {
                assert_action_test(tc);
            }
        }
    }

    /// OP_LOG.md §9: every production transaction is named. A transaction OPENED
    /// inside an action's batch takes the action's name by ANY bracket
    /// (`edit_document`, `with_txn`, a direct `begin_txn`), so no case of the
    /// action corpus journals an anonymous transaction. Mirrors Swift's
    /// `everyActionCorpusTransactionIsNamed` (row 415).
    #[cfg(feature = "web")]
    #[test]
    fn every_action_corpus_transaction_is_named() {
        let mut cases = 0usize;
        let mut txns = 0usize;
        let mut unnamed: Vec<String> = Vec::new();
        for fixture in ACTION_FIXTURES {
            let json_str = read_fixture(&format!("actions/{}", fixture));
            let tests: serde_json::Value = serde_json::from_str(&json_str)
                .unwrap_or_else(|e| panic!("action fixture {} is not valid JSON: {}", fixture, e));
            for tc in tests.as_array().unwrap() {
                cases += 1;
                let name = tc["name"].as_str().unwrap_or("?");
                let (st, _) = run_action_model_deferred(tc);
                for t in st.tabs[st.active_tab].model.journal() {
                    txns += 1;
                    if t.name.as_deref().unwrap_or("").is_empty() {
                        unnamed.push(format!("{fixture}/{name}"));
                    }
                }
            }
        }
        assert!(cases >= 233, "the action corpus ran {cases} cases");
        assert!(txns >= 161, "the action corpus journaled {txns} transactions");
        assert!(
            unnamed.is_empty(),
            "{} anonymous transactions: {:?}",
            unnamed.len(),
            unnamed
        );
    }

    #[cfg(feature = "web")]
    /// Bootstrap helper: generate expected JSON for action tests.
    /// Run with: cargo test generate_action_expected -- --ignored --nocapture
    #[test]
    #[ignore]
    fn generate_action_expected() {
        for fixture in ACTION_FIXTURES {
            let json_str = read_fixture(&format!("actions/{}", fixture));
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            for tc in tests.as_array().unwrap() {
                let name = tc["name"].as_str().unwrap();
                let expected_file = tc["expected_json"].as_str().unwrap();
                let actual = run_action_test(tc);
                let path = format!("{}/actions/{}", FIXTURES, expected_file);
                std::fs::write(&path, &actual)
                    .unwrap_or_else(|e| panic!("Failed to write {}: {}", path, e));
                eprintln!("Generated: {} -> {}", name, expected_file);
            }
        }
    }

    // ===============================================================
    // KEY-RESOLUTION corpus (TESTING_STRATEGY.md §5 rec 3)
    // ---------------------------------------------------------------
    // Sibling to the GESTURE and ACTION corpora. Where those drive the
    // canvas-tool seam and the dispatch_action seam, this corpus pins
    // the PURE key→action RESOLUTION step: `resolve_key(chord)` maps a
    // normalized, framework-neutral key chord {key, ctrl, shift, alt,
    // meta} to the bundle `shortcuts` table's {action, params} (or
    // null). The framework event → chord BINDING stays on the manual
    // floor (§5); only resolution is byte-gated here.
    //
    // Unlike the gesture/action corpora the output is NOT a document —
    // it is the resolved command itself, so there is no setup_svg and
    // no dispatch. Each fixture group lists `cases` (a name + chord);
    // the runner resolves every chord against the once-loaded bundle
    // `shortcuts` array and emits a CANONICAL JSON array of
    // {name, result} (sorted object keys, compact) compared to the
    // Rust-generated golden. The canonical serializer (`canon_value`)
    // sorts object keys so the byte comparison is order-independent and
    // identical across the four apps.
    // ===============================================================

    /// Key-resolution fixture files under `test_fixtures/keys/`.
    const KEY_FIXTURES: &[&str] = &["key_resolution.json"];

    /// Resolve every chord in a fixture group against the once-loaded
    /// bundle `shortcuts` table and return the canonical result array.
    /// Delegates to the SHARED corpus replay path
    /// (`recorder::replay::run_key_group_json` — the canonical
    /// serializer `canon_value` and the resolution loop live there),
    /// the same code the recorder ingest generator runs.
    fn run_key_test(group: &serde_json::Value) -> String {
        crate::recorder::replay::run_key_group_json(group)
    }

    /// Replay a key fixture group and compare the canonical result array
    /// against the pinned golden, dumping EXPECTED/ACTUAL on mismatch.
    fn assert_key_test(group: &serde_json::Value) {
        let name = group["name"].as_str().unwrap();
        let expected_file = group["expected_json"].as_str().unwrap();
        let expected = read_fixture(&format!("keys/{}", expected_file));
        let expected = expected.trim();
        let actual = run_key_test(group);
        if actual != expected {
            eprintln!("=== EXPECTED ({}) ===", name);
            eprintln!("{}", expected);
            eprintln!("=== ACTUAL ({}) ===", name);
            eprintln!("{}", actual);
            panic!("Key test '{}' failed: canonical JSON mismatch", name);
        }
    }

    #[test]
    fn key_corpus() {
        for fixture in KEY_FIXTURES {
            let json_str = read_fixture(&format!("keys/{}", fixture));
            let groups: serde_json::Value = serde_json::from_str(&json_str)
                .unwrap_or_else(|e| panic!("key fixture {} is not valid JSON: {}", fixture, e));
            for group in groups.as_array().unwrap() {
                assert_key_test(group);
            }
        }
    }

    /// Bootstrap helper: generate expected JSON for key tests.
    /// Run with: cargo test generate_key_expected -- --ignored --nocapture
    #[test]
    #[ignore]
    fn generate_key_expected() {
        for fixture in KEY_FIXTURES {
            let json_str = read_fixture(&format!("keys/{}", fixture));
            let groups: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            for group in groups.as_array().unwrap() {
                let name = group["name"].as_str().unwrap();
                let expected_file = group["expected_json"].as_str().unwrap();
                let actual = run_key_test(group);
                let path = format!("{}/keys/{}", FIXTURES, expected_file);
                std::fs::write(&path, &actual)
                    .unwrap_or_else(|e| panic!("Failed to write {}: {}", path, e));
                eprintln!("Generated: {} -> {}", name, expected_file);
            }
        }
    }

    /// Bootstrap: generate the live-element round-trip fixtures
    /// (live_compound_roundtrip / live_reference_roundtrip). Run with:
    ///   cargo test generate_live_fixtures -- --ignored --nocapture
    #[test]
    #[ignore]
    fn generate_live_fixtures() {
        use crate::geometry::element::{Element, RectElem, CommonProps, Color, Fill};
        use crate::document::document::Document;
        use crate::geometry::live::{
            CompoundShape, CompoundOperation, ReferenceElem, ElementRef, LiveVariant,
        };
        use std::rc::Rc;
        let mk_rect = |x: f64| Rc::new(Element::Rect(RectElem {
            x, y: 0.0, width: 36.0, height: 36.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        }));
        // Compound: subtract-front over two rects (exercises `operation`).
        let compound = Element::Live(LiveVariant::CompoundShape(CompoundShape {
            operation: CompoundOperation::SubtractFront,
            operands: vec![mk_rect(0.0), mk_rect(20.0)],
            fill: None, stroke: None, common: CommonProps::default(),
        }));
        let mut doc_c = Document::default();
        // Document::default() seeds a random layer id and a random-id default
        // artboard; clear both so the fixture is deterministic and
        // regeneration-stable (matching the SVG-derived fixtures' shape).
        doc_c.layers[0].common_mut().id = None;
        doc_c.artboards.clear();
        doc_c.layers[0].children_mut().unwrap().push(Rc::new(compound));
        std::fs::write(
            format!("{}/expected/live_compound_roundtrip.json", FIXTURES),
            document_to_test_json(&doc_c),
        ).unwrap();
        // Reference: a rect with id "r1" plus a reference targeting it.
        let mut rect = RectElem {
            x: 0.0, y: 0.0, width: 36.0, height: 36.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        };
        rect.common.id = Some("r1".into());
        let reference = Element::Live(LiveVariant::Reference(
            ReferenceElem::new(ElementRef("r1".into()), CommonProps::default())));
        let mut doc_r = Document::default();
        doc_r.layers[0].common_mut().id = None;
        doc_r.artboards.clear();
        {
            let kids = doc_r.layers[0].children_mut().unwrap();
            kids.push(Rc::new(Element::Rect(rect)));
            kids.push(Rc::new(reference));
        }
        std::fs::write(
            format!("{}/expected/live_reference_roundtrip.json", FIXTURES),
            document_to_test_json(&doc_r),
        ).unwrap();
        // Phase 2a SVG fixtures: the SVG form (compound -> <g data-jas-live
        // ...data-jas-operation>, reference -> <use href>) plus the json it
        // parses back to (for the svg_parse cross-language pin). Generated from
        // the writer so they round-trip stably.
        let svg_c = document_to_svg(&doc_c);
        std::fs::write(format!("{}/svg/live_compound.svg", FIXTURES), &svg_c).unwrap();
        std::fs::write(
            format!("{}/expected/live_compound.json", FIXTURES),
            document_to_test_json(&svg_to_document(&svg_c)),
        ).unwrap();
        let svg_r = document_to_svg(&doc_r);
        std::fs::write(format!("{}/svg/live_reference.svg", FIXTURES), &svg_r).unwrap();
        std::fs::write(
            format!("{}/expected/live_reference.json", FIXTURES),
            document_to_test_json(&svg_to_document(&svg_r)),
        ).unwrap();
        eprintln!("Generated live_*_roundtrip.json + svg/live_*.svg + expected/live_*.json");
    }

    /// Build the shared DEPENDENCY INDEX test document programmatically
    /// (REFERENCE_GRAPH.md §3). One layer containing, in z-order:
    ///   - a plain rect A with id "a" (a targetable reference target);
    ///   - two references r1, r2 both targeting "a";
    ///   - a dangling reference r3 targeting "ghost" (absent);
    ///   - a 2-cycle: c1 -> c2 and c2 -> c1;
    ///   - a CompoundShape (subtract_front, two rect operands) whose FIRST
    ///     operand carries id "op1", and a reference r4 targeting "op1".
    /// r4 must NOT come out dangling: a copy goes on showing its original when
    /// that has become an operand (LIVE.md).
    ///
    /// Construct it here (not as a parsed string) so the document is
    /// unambiguous; the two generated fixtures then let the sibling apps parse
    /// the SAME doc and compare the SAME canonical index.
    fn dependency_index_test_document() -> crate::document::document::Document {
        use crate::geometry::element::{Element, RectElem, CommonProps, Color, Fill};
        use crate::document::document::Document;
        use crate::geometry::live::{
            CompoundShape, CompoundOperation, ReferenceElem, ElementRef, LiveVariant,
        };
        use std::rc::Rc;

        let rect = |id: Option<&str>, x: f64| {
            Rc::new(Element::Rect(RectElem {
                x, y: 0.0, width: 36.0, height: 36.0, rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::BLACK)), stroke: None,
                common: CommonProps { id: id.map(String::from), ..Default::default() },
                fill_gradient: None, stroke_gradient: None,
            }))
        };
        let reference = |id: &str, target: &str| {
            Rc::new(Element::Live(LiveVariant::Reference(ReferenceElem::new(
                ElementRef(target.to_string()),
                CommonProps { id: Some(id.to_string()), ..Default::default() },
            ))))
        };
        // Compound whose first operand carries id "op1"; the compound itself
        // carries id "cs".
        let compound = Rc::new(Element::Live(LiveVariant::CompoundShape(CompoundShape {
            operation: CompoundOperation::SubtractFront,
            operands: vec![rect(Some("op1"), 0.0), rect(None, 20.0)],
            fill: None, stroke: None,
            common: CommonProps { id: Some("cs".into()), ..Default::default() },
        })));

        let mut doc = Document::default();
        // Clear the random layer id + default artboard so the input fixture is
        // deterministic and regeneration-stable (matching the live fixtures).
        doc.layers[0].common_mut().id = None;
        doc.artboards.clear();
        {
            let kids = doc.layers[0].children_mut().unwrap();
            kids.push(rect(Some("a"), 0.0));
            kids.push(reference("r1", "a"));
            kids.push(reference("r2", "a"));
            kids.push(reference("r3", "ghost"));
            kids.push(reference("c1", "c2"));
            kids.push(reference("c2", "c1"));
            kids.push(compound);
            kids.push(reference("r4", "op1"));
            // Row 325: an ID-LESS reference to `a` (an imported `<use
            // href="#a"/>`), keyed by its path "/0/8" and never a target.
            kids.push(Rc::new(Element::Live(LiveVariant::Reference(ReferenceElem::new(
                ElementRef("a".to_string()), CommonProps::default())))));
        }
        doc
    }

    /// Bootstrap: generate the shared dependency-index fixtures. Run with:
    ///   cargo test generate_dependency_index_fixtures -- --ignored --nocapture
    /// Emits two fixtures (Rust is the source of truth for the canonical shape):
    ///   - expected/dependency_index_input.json — the input Document in
    ///     canonical test_json, so the sibling apps parse the identical doc;
    ///   - expected/dependency_index.json — the canonical serialized index.
    #[test]
    #[ignore]
    fn generate_dependency_index_fixtures() {
        use crate::document::dependency_index::{
            dependency_index, dependency_index_to_test_json,
        };
        let doc = dependency_index_test_document();
        std::fs::write(
            format!("{}/expected/dependency_index_input.json", FIXTURES),
            document_to_test_json(&doc),
        ).unwrap();
        let idx = dependency_index(&doc);
        std::fs::write(
            format!("{}/expected/dependency_index.json", FIXTURES),
            dependency_index_to_test_json(&idx),
        ).unwrap();
        eprintln!("Generated expected/dependency_index_input.json + dependency_index.json");
    }

    /// Cross-language pin (REFERENCE_GRAPH.md §3): read the shared input
    /// document fixture, build the dependency index, serialize it, and assert
    /// byte-equality with the shared index fixture. All five apps run this same
    /// pair of fixtures; passing means Rust agrees on the canonical index shape.
    #[test]
    fn dependency_index_cross_language() {
        use crate::document::dependency_index::{
            dependency_index, dependency_index_to_test_json,
        };
        // Parse the shared input document.
        let input = read_fixture("expected/dependency_index_input.json");
        let input = input.trim();
        let doc = test_json_to_document(input);

        // Sanity: the parsed input must re-serialize to itself (the fixture is
        // canonical), so the index is computed over the same doc all apps see.
        assert_eq!(
            document_to_test_json(&doc),
            input,
            "dependency_index_input.json is not canonical: parse->serialize changed it"
        );

        // Build + serialize the index, compare with the expected fixture.
        let actual = dependency_index_to_test_json(&dependency_index(&doc));
        let expected = read_fixture("expected/dependency_index.json");
        let expected = expected.trim();
        if actual != expected {
            eprintln!("=== EXPECTED (dependency_index) ===");
            eprintln!("{}", expected);
            eprintln!("=== ACTUAL (dependency_index) ===");
            eprintln!("{}", actual);
            panic!("dependency_index cross-language test failed: canonical JSON mismatch");
        }
    }

    /// A richer, fully-acyclic chain/diamond document for the topo-order pin
    /// (REFERENCE_GRAPH.md §8 Phase 4a). The primary `dependency_index` fixture
    /// is mostly cycle + dangling, so it exercises little of the topological
    /// ordering; this one is a multi-level DAG:
    ///   - a rect `b` (no deps);
    ///   - a chain `s1 -> b`, then `s2 -> s1` (s2 depends on s1 depends on b);
    ///   - two refs `t1 -> b`, `t2 -> b` (b has multiple referrers);
    ///   - `d1 -> s1` (a diamond: s1 is referenced by both s2 and d1).
    /// No cycles, no dangling. The expected `topo_order` is the deterministic
    /// level-by-level Kahn output: b, s1, t1, t2, d1, s2 (level 0 {b} frees
    /// {s1,t1,t2}; emitting s1 at level 1 frees {d1,s2} for level 2 —
    /// dependencies-first; verified in the chain unit test). Constructed here so
    /// the document is unambiguous.
    fn dependency_index_chain_document() -> crate::document::document::Document {
        use crate::geometry::element::{Element, RectElem, CommonProps, Color, Fill};
        use crate::document::document::Document;
        use crate::geometry::live::{ReferenceElem, ElementRef, LiveVariant};
        use std::rc::Rc;

        let rect = |id: Option<&str>, x: f64| {
            Rc::new(Element::Rect(RectElem {
                x, y: 0.0, width: 36.0, height: 36.0, rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::BLACK)), stroke: None,
                common: CommonProps { id: id.map(String::from), ..Default::default() },
                fill_gradient: None, stroke_gradient: None,
            }))
        };
        let reference = |id: &str, target: &str| {
            Rc::new(Element::Live(LiveVariant::Reference(ReferenceElem::new(
                ElementRef(target.to_string()),
                CommonProps { id: Some(id.to_string()), ..Default::default() },
            ))))
        };

        let mut doc = Document::default();
        // Clear the random layer id + default artboard for a deterministic,
        // regeneration-stable input fixture (matching the primary fixture).
        doc.layers[0].common_mut().id = None;
        doc.artboards.clear();
        {
            let kids = doc.layers[0].children_mut().unwrap();
            kids.push(rect(Some("b"), 0.0));
            kids.push(reference("s1", "b"));
            kids.push(reference("s2", "s1"));
            kids.push(reference("t1", "b"));
            kids.push(reference("t2", "b"));
            kids.push(reference("d1", "s1"));
        }
        doc
    }

    /// Bootstrap: generate the shared chain/diamond dependency-index fixtures.
    /// Run with:
    ///   cargo test generate_dependency_index_chain_fixtures -- --ignored --nocapture
    /// Emits two fixtures (Rust is the source of truth for the canonical shape):
    ///   - expected/dependency_index_chain_input.json — the input Document;
    ///   - expected/dependency_index_chain.json — the canonical serialized index
    ///     (incl. topo_order in topological sequence).
    #[test]
    #[ignore]
    fn generate_dependency_index_chain_fixtures() {
        use crate::document::dependency_index::{
            dependency_index, dependency_index_to_test_json,
        };
        let doc = dependency_index_chain_document();
        std::fs::write(
            format!("{}/expected/dependency_index_chain_input.json", FIXTURES),
            document_to_test_json(&doc),
        ).unwrap();
        let idx = dependency_index(&doc);
        std::fs::write(
            format!("{}/expected/dependency_index_chain.json", FIXTURES),
            dependency_index_to_test_json(&idx),
        ).unwrap();
        eprintln!(
            "Generated expected/dependency_index_chain_input.json + dependency_index_chain.json"
        );
    }

    /// Cross-language pin for the chain/diamond graph (REFERENCE_GRAPH.md §8
    /// Phase 4a): read the shared input document, build the index, serialize it,
    /// and assert byte-equality with the shared chain fixture. Exercises
    /// multi-level topological ordering that the primary fixture cannot.
    #[test]
    fn dependency_index_chain_cross_language() {
        use crate::document::dependency_index::{
            dependency_index, dependency_index_to_test_json,
        };
        let input = read_fixture("expected/dependency_index_chain_input.json");
        let input = input.trim();
        let doc = test_json_to_document(input);

        // Sanity: the parsed input must re-serialize to itself (it is canonical).
        assert_eq!(
            document_to_test_json(&doc),
            input,
            "dependency_index_chain_input.json is not canonical: parse->serialize changed it"
        );

        let actual = dependency_index_to_test_json(&dependency_index(&doc));
        let expected = read_fixture("expected/dependency_index_chain.json");
        let expected = expected.trim();
        if actual != expected {
            eprintln!("=== EXPECTED (dependency_index_chain) ===");
            eprintln!("{}", expected);
            eprintln!("=== ACTUAL (dependency_index_chain) ===");
            eprintln!("{}", actual);
            panic!("dependency_index_chain cross-language test failed: canonical JSON mismatch");
        }
    }

    // ---------------------------------------------------------------
    // orphaned_references predicate (reference-aware delete core)
    // ---------------------------------------------------------------

    /// The shared orphaned-references fixture cases, computed by the Rust
    /// implementation over `dependency_index_input.json` and hand-verified
    /// (REFERENCE_GRAPH.md, locked semantics). The case array ORDER is part of
    /// the contract — it is the file's order, identical across all apps.
    ///
    /// Layer 0 z-order: a=[0,0], r1->a=[0,1], r2->a=[0,2], r3->ghost=[0,3],
    /// c1->c2=[0,4], c2->c1=[0,5], cs=[0,6] (operand id op1), r4->op1=[0,7],
    /// and the ID-LESS reference ->a at [0,8], keyed "/0/8" (row 325).
    fn orphaned_references_cases() -> Vec<(Vec<Vec<usize>>, Vec<String>)> {
        vec![
            // delete `a` -> all three refs to it are orphaned, the id-less one
            // by its path key ("/" sorts before every letter).
            (vec![vec![0, 0]], vec!["/0/8".to_string(), "r1".to_string(), "r2".to_string()]),
            // delete `a` + r1 -> r2 and the id-less ref orphaned (r1 is itself deleted).
            (vec![vec![0, 0], vec![0, 1]], vec!["/0/8".to_string(), "r2".to_string()]),
            // delete `a` + the id-less ref -> r1, r2 (the id-less ref is itself deleted).
            (vec![vec![0, 0], vec![0, 8]], vec!["r1".to_string(), "r2".to_string()]),
            // delete the id-less ref alone -> nothing (nothing can reference it).
            (vec![vec![0, 8]], vec![]),
            // delete r1 (an instance) -> nothing orphaned (instances have no rdeps).
            (vec![vec![0, 1]], vec![]),
            // delete c1 -> c2 (which references c1) is orphaned.
            (vec![vec![0, 4]], vec!["c2".to_string()]),
            // delete the compound `cs` -> r4, which shows its operand op1.
            (vec![vec![0, 6]], vec!["r4".to_string()]),
        ]
    }

    /// Bootstrap: generate the shared orphaned-references fixture. Run with:
    ///   cargo test generate_orphaned_references_fixture -- --ignored --nocapture
    /// Emits `expected/orphaned_references.json` — a canonical JSON array of
    /// `{"delete_paths":[..],"orphaned":[sorted ids]}` cases, computed by the
    /// Rust implementation (the source of truth for the canonical shape).
    #[test]
    #[ignore]
    fn generate_orphaned_references_fixture() {
        use crate::document::dependency_index::{
            orphaned_references, orphaned_references_cases_to_test_json,
        };
        let doc = dependency_index_test_document();
        // Compute each case's `orphaned` from the implementation (not the
        // hand-written expectation) so the fixture is the function's own output.
        let cases: Vec<(Vec<Vec<usize>>, Vec<String>)> = orphaned_references_cases()
            .into_iter()
            .map(|(paths, _)| {
                let orphaned = orphaned_references(&doc, &paths);
                (paths, orphaned)
            })
            .collect();
        std::fs::write(
            format!("{}/expected/orphaned_references.json", FIXTURES),
            orphaned_references_cases_to_test_json(&cases),
        )
        .unwrap();
        eprintln!("Generated expected/orphaned_references.json");
    }

    /// Cross-language pin (REFERENCE_GRAPH.md): parse the shared input document,
    /// read the shared orphaned-references fixture, and for each case assert that
    /// `orphaned_references(doc, &delete_paths)` equals the expected ids. All
    /// apps run this same pair of fixtures.
    #[test]
    fn orphaned_references_cross_language() {
        use crate::document::dependency_index::orphaned_references;

        let input = read_fixture("expected/dependency_index_input.json");
        let doc = test_json_to_document(input.trim());

        let cases_json = read_fixture("expected/orphaned_references.json");
        let cases: serde_json::Value = serde_json::from_str(cases_json.trim())
            .expect("orphaned_references.json is valid JSON");
        let cases = cases.as_array().expect("orphaned_references.json is an array");

        for (i, case) in cases.iter().enumerate() {
            let delete_paths: Vec<Vec<usize>> = case["delete_paths"]
                .as_array()
                .expect("delete_paths is an array")
                .iter()
                .map(|p| {
                    p.as_array()
                        .expect("a path is an array")
                        .iter()
                        .map(|n| n.as_u64().expect("path index is a number") as usize)
                        .collect()
                })
                .collect();
            let expected: Vec<String> = case["orphaned"]
                .as_array()
                .expect("orphaned is an array")
                .iter()
                .map(|s| s.as_str().expect("an orphaned id is a string").to_string())
                .collect();

            let actual = orphaned_references(&doc, &delete_paths);
            assert_eq!(
                actual, expected,
                "orphaned_references cross-language case {} ({:?}) mismatch: expected {:?}, got {:?}",
                i, delete_paths, expected, actual
            );
        }
    }

    fn run_operation_fixture(fixture: &str) {
        let json_str = read_fixture(fixture);
        let tests: serde_json::Value = serde_json::from_str(&json_str)
            .unwrap_or_else(|e| panic!("Failed to parse {}: {}", fixture, e));
        for tc in tests.as_array().unwrap() {
            assert_operation_test(tc);
        }
    }

    // ===============================================================
    // PRESERVATION corpus — the DOCUMENT-LEVEL INVARIANT GATE
    // (transcripts/EDIT_SEMANTICS_FREEZE.md §4.1, the primary tier).
    //
    // The freeze's own finding is that a per-copy-API battery is
    // structurally blind to the gravest violation class: inline
    // container rebuilds are not copy APIs, so no battery would ever be
    // written for them. This gate does not look at any copy site. It
    // serializes the WHOLE document before and after an edit and asserts
    // six invariants over the canonical (cross-language) test JSON —
    // "one predicate both ports can fail identically" (§4.2). The Swift
    // twin in JasSwift/Tests/CrossLanguageTests.swift evaluates exactly
    // the same six names over exactly the same vectors.
    //
    // A vector may PIN a known violation for this port. A pinned
    // invariant is asserted to FAIL: fixing the site turns this gate red
    // until the pin is removed, so a pin can never rot into a silent
    // suppression. `scripts/check_preservation_corpus.py` gates the data
    // shape (V1-V5 anti-vacuity).
    // ===============================================================

    /// One evaluated invariant: `None` = held, `Some(why)` = violated.
    type InvResult = (&'static str, Option<String>);

    /// Recursively collect every id-bearing element of a canonical
    /// document JSON: the ids in document order, and each id's own
    /// attribute object with `children` stripped (a container that
    /// legitimately gained or lost a child still has ITS OWN fields
    /// compared — that is the T4 bystander predicate).
    fn preservation_walk(
        node: &serde_json::Value,
        ids: &mut Vec<String>,
        attrs: &mut std::collections::HashMap<String, serde_json::Value>,
    ) {
        match node {
            serde_json::Value::Array(items) => {
                for it in items {
                    preservation_walk(it, ids, attrs);
                }
            }
            serde_json::Value::Object(obj) => {
                if obj.contains_key("type")
                    && let Some(id) = obj.get("id").and_then(|v| v.as_str())
                {
                    ids.push(id.to_string());
                    let mut stripped = obj.clone();
                    stripped.remove("children");
                    attrs.insert(id.to_string(), serde_json::Value::Object(stripped));
                }
                for key in ["layers", "children", "symbols"] {
                    if let Some(v) = obj.get(key) {
                        preservation_walk(v, ids, attrs);
                    }
                }
            }
            _ => {}
        }
    }

    struct PreservationSnapshot {
        ids: Vec<String>,
        attrs: std::collections::HashMap<String, serde_json::Value>,
    }

    fn preservation_snapshot(doc_json: &str) -> PreservationSnapshot {
        let v: serde_json::Value = serde_json::from_str(doc_json)
            .expect("canonical document JSON parses");
        let mut ids = Vec::new();
        let mut attrs = std::collections::HashMap::new();
        preservation_walk(&v, &mut ids, &mut attrs);
        PreservationSnapshot { ids, attrs }
    }

    fn str_list(tc: &serde_json::Value, key: &str) -> Vec<String> {
        tc[key]
            .as_array()
            .unwrap_or_else(|| panic!("preservation vector needs a '{key}' array"))
            .iter()
            .map(|v| v.as_str().expect("a string").to_string())
            .collect()
    }

    /// Evaluate the six document-level invariants for one vector.
    fn preservation_invariants_for(
        tc: &serde_json::Value,
        before: &PreservationSnapshot,
        after: &PreservationSnapshot,
    ) -> Vec<InvResult> {
        use std::collections::BTreeSet;
        let subject: BTreeSet<String> = str_list(tc, "subject_ids").into_iter().collect();
        let consumed: BTreeSet<String> = str_list(tc, "consumed_ids").into_iter().collect();
        let speaks_to: BTreeSet<String> = str_list(tc, "speaks_to").into_iter().collect();
        let want_fresh = tc["expected_fresh_ids"].as_u64().expect("expected_fresh_ids") as usize;

        let before_set: BTreeSet<&String> = before.ids.iter().collect();
        let after_set: BTreeSet<&String> = after.ids.iter().collect();

        let mut out: Vec<InvResult> = Vec::new();

        // id_uniqueness — the REFERENCE_GRAPH.md §2.5 uniqueness invariant,
        // document-wide, after the edit.
        let mut dups: Vec<&String> = Vec::new();
        for id in &after.ids {
            if after.ids.iter().filter(|o| *o == id).count() > 1 && !dups.contains(&id) {
                dups.push(id);
            }
        }
        out.push((
            "id_uniqueness",
            if dups.is_empty() {
                None
            } else {
                Some(format!("id(s) appear more than once after the edit: {dups:?}"))
            },
        ));

        // id_survival — every identity the edit did not consume is still there.
        let lost: Vec<&&String> = before_set
            .iter()
            .filter(|id| !consumed.contains(**id) && !after_set.contains(**id))
            .collect();
        out.push((
            "id_survival",
            if lost.is_empty() {
                None
            } else {
                Some(format!("id(s) present before and NOT consumed vanished: {lost:?}"))
            },
        ));

        // consumed_ids_die — over-preservation is a violation too (§3.3).
        let survived: Vec<&String> = consumed.iter().filter(|id| after_set.contains(id)).collect();
        out.push((
            "consumed_ids_die",
            if survived.is_empty() {
                None
            } else {
                Some(format!(
                    "id(s) the edit consumed rode out on the result: {survived:?}"
                ))
            },
        ));

        // fresh_ids — how many identities the edit minted.
        let fresh: Vec<&&String> = after_set.iter().filter(|id| !before_set.contains(**id)).collect();
        out.push((
            "fresh_ids",
            if fresh.len() == want_fresh {
                None
            } else {
                Some(format!(
                    "expected {want_fresh} freshly minted id(s), got {} ({fresh:?})",
                    fresh.len()
                ))
            },
        ));

        // bystanders_unchanged — T4, including the containers the edit
        // rebuilt to reach its target. Compared only for bystanders that
        // still carry their id after the edit; a bystander whose id was
        // destroyed is id_survival's failure, not this one's.
        let mut byst_fail: Vec<String> = Vec::new();
        for id in &before_set {
            if subject.contains(*id) || consumed.contains(*id) {
                continue;
            }
            let (Some(b), Some(a)) = (before.attrs.get(*id), after.attrs.get(*id)) else {
                continue;
            };
            if b != a {
                byst_fail.push(format!("{id}: {b} -> {a}"));
            }
        }
        out.push((
            "bystanders_unchanged",
            if byst_fail.is_empty() {
                None
            } else {
                Some(format!("bystander attributes changed: {byst_fail:?}"))
            },
        ));

        // subject_fields_only — clause 1: only the spoken-to keys may differ.
        let mut subj_fail: Vec<String> = Vec::new();
        for id in &subject {
            let (Some(b), Some(a)) = (before.attrs.get(id), after.attrs.get(id)) else {
                continue;
            };
            let bo = b.as_object().unwrap();
            let ao = a.as_object().unwrap();
            let keys: BTreeSet<&String> = bo.keys().chain(ao.keys()).collect();
            for k in keys {
                if speaks_to.contains(k) {
                    continue;
                }
                if bo.get(k) != ao.get(k) {
                    subj_fail.push(format!("{id}.{k}: {:?} -> {:?}", bo.get(k), ao.get(k)));
                }
            }
        }
        out.push((
            "subject_fields_only",
            if subj_fail.is_empty() {
                None
            } else {
                Some(format!(
                    "subject changed keys outside speaks_to {speaks_to:?}: {subj_fail:?}"
                ))
            },
        ));

        out
    }

    /// Anti-vacuity, asserted at RUNTIME (the data-shape half lives in
    /// `scripts/check_preservation_corpus.py`): the edit must have changed
    /// the document, every named id must have existed before it, and there
    /// must be at least one bystander to watch.
    fn assert_preservation_not_vacuous(
        name: &str,
        tc: &serde_json::Value,
        before_json: &str,
        after_json: &str,
        before: &PreservationSnapshot,
        after: &PreservationSnapshot,
    ) {
        assert_ne!(
            before_json, after_json,
            "preservation vector '{name}' left the document byte-identical — \
             every invariant over it would be vacuously true"
        );
        for key in ["subject_ids", "consumed_ids"] {
            for id in str_list(tc, key) {
                assert!(
                    before.ids.contains(&id),
                    "preservation vector '{name}' names {key} id '{id}', which is \
                     absent from the loaded setup document"
                );
            }
        }
        let named: Vec<String> = str_list(tc, "subject_ids")
            .into_iter()
            .chain(str_list(tc, "consumed_ids"))
            .collect();
        let bystanders = before.ids.iter().filter(|i| !named.contains(i)).count();
        assert!(
            bystanders > 0,
            "preservation vector '{name}' has no bystander — T4 is unwatchable here"
        );

        // `bystander_fields_present` (optional) is the DOCUMENT-LEVEL form of
        // §3.1's anti-vacuity guard: "every battery asserts its fixture
        // differs from the default in every non-subject field, because a rich
        // fixture that silently decays to defaults passes on nothing".
        // `bystanders_unchanged` compares before against after, so a setup
        // that lost its mask on the way IN would compare two identical
        // mask-less snapshots and pass. Naming a field here asserts the
        // BEFORE snapshot really carries it.
        //
        // A dotted name `a.b` means: top-level key `a` is present and its
        // canonical JSON value contains the key `b` — the shape that reaches
        // the four stroke fields, which live inside the `stroke` value rather
        // than beside it. The two ports implement the identical rule.
        if let Some(map) = tc.get("bystander_fields_present").and_then(|v| v.as_object()) {
            let named: Vec<String> = str_list(tc, "subject_ids")
                .into_iter()
                .chain(str_list(tc, "consumed_ids"))
                .collect();
            for (id, keys) in map {
                assert!(
                    !named.contains(id),
                    "preservation vector '{name}' lists '{id}' under \
                     bystander_fields_present, but the vector NAMES it — a \
                     subject is not a bystander"
                );
                let attrs = before.attrs.get(id).unwrap_or_else(|| panic!(
                    "preservation vector '{name}' names bystander '{id}', which \
                     is absent from the loaded setup document"));
                let obj = attrs.as_object().expect("an element attribute object");
                for key in keys.as_array().expect("an array of field names") {
                    let key = key.as_str().expect("field names are strings");
                    match key.split_once('.') {
                        None => assert!(
                            obj.contains_key(key),
                            "preservation vector '{name}': bystander '{id}' was \
                             declared to carry '{key}', but the loaded setup does \
                             not — the fixture decayed to defaults and every \
                             invariant over that field is vacuous"),
                        Some((outer, inner)) => {
                            let v = obj.get(outer).unwrap_or_else(|| panic!(
                                "preservation vector '{name}': bystander '{id}' \
                                 has no '{outer}' at all, so '{key}' cannot be \
                                 carried"));
                            assert!(
                                crate::geometry::test_json::canonical_json_value(v)
                                    .contains(&format!("\"{inner}\":")),
                                "preservation vector '{name}': bystander '{id}' \
                                 was declared to carry '{key}', but its '{outer}' \
                                 is {v} — the fixture decayed to defaults");
                        }
                    }
                }
            }
        }

        // `must_change` (optional) turns `speaks_to` from a PERMISSION into a
        // CLAIM. `subject_fields_only` only forbids differences OUTSIDE
        // `speaks_to`, so listing a key there makes the gate blind to it: an
        // implementation that stopped writing the key entirely would still be
        // green. Naming it here asserts the edit really does rewrite it, which
        // is what lets a corpus vector separate a behaviour rather than merely
        // tolerate it — e.g. the blob 1-match vector, whose `fill_rule` claim
        // is the ring term (T1's third closure) made visible to the corpus.
        if let Some(keys) = tc.get("must_change").and_then(|v| v.as_array()) {
            for id in str_list(tc, "subject_ids") {
                let (Some(b), Some(a)) = (before.attrs.get(&id), after.attrs.get(&id))
                else {
                    panic!(
                        "preservation vector '{name}' declares must_change but \
                         subject '{id}' is missing from one of the snapshots"
                    );
                };
                for key in keys {
                    let key = key.as_str().expect("must_change entries are strings");
                    assert_ne!(
                        b.get(key), a.get(key),
                        "preservation vector '{name}' claims the edit rewrites \
                         {id}.{key}, but it is unchanged — the claim is stale, \
                         or the behaviour it watches has regressed"
                    );
                }
            }
        }
    }

    /// THE DOCUMENT-LEVEL INVARIANT GATE. Runs every
    /// `test_fixtures/preservation/*.json` vector through the production op
    /// dispatcher and asserts the six invariants over the whole document.
    /// Read the corpus file and return its vectors, refusing any shape that
    /// would let an EMPTIED corpus pass.
    ///
    /// Measured on 2026-07-28: with the file rewritten to `[]` this test
    /// printed `ok` in 0.00s, and so did its Swift twin and both script
    /// gates — the loop below has nothing to iterate and every assertion
    /// inside it is skipped rather than failed. The floor is declared by the
    /// corpus itself (`min_vectors`) so it lives in ONE place instead of as a
    /// magic number in four, and the bare-array form is REFUSED rather than
    /// tolerated, because a tolerant reader would accept `[]` again.
    fn preservation_vectors(json_str: &str) -> Vec<serde_json::Value> {
        let root: serde_json::Value = serde_json::from_str(json_str)
            .expect("preservation_invariants.json parses");
        let obj = root.as_object().expect(
            "the preservation corpus's top level must be an OBJECT carrying \
             'min_vectors' and 'vectors' — a bare array cannot declare its own \
             floor, which is how emptying it to `[]` turned all four gates green",
        );
        let min = obj
            .get("min_vectors")
            .and_then(|v| v.as_u64())
            .expect("the preservation corpus must declare 'min_vectors'")
            as usize;
        assert!(min >= 1, "min_vectors must be at least 1 — a floor of zero is not a floor");
        let vectors = obj
            .get("vectors")
            .and_then(|v| v.as_array())
            .expect("the preservation corpus must carry a 'vectors' array")
            .clone();
        assert!(
            vectors.len() >= min,
            "preservation corpus declares min_vectors={min} but carries {} — \
             vectors were removed without lowering the floor the corpus states \
             about itself",
            vectors.len()
        );
        vectors
    }

    #[cfg(feature = "web")]
    #[test]
    fn preservation_invariants() {
        let json_str = read_fixture("preservation/preservation_invariants.json");
        let tests = preservation_vectors(&json_str);
        let mut failures: Vec<String> = Vec::new();

        for tc in &tests {
            let name = tc["name"].as_str().expect("a name");

            // BEFORE: the setup document, loaded and serialized with no ops.
            let before_model = Model::new(setup_document(tc), None);
            let before_json = <DocumentOps as OpWorld>::to_test_json(&before_model);

            // AFTER. A vector drives its edit through ONE of two production
            // paths, chosen by its own shape: `events` replays pointer input
            // through the real tool (the gesture corpus's runner), `txns`
            // dispatches ops. The gesture arm is not a convenience — the blob
            // brush's commit arms are a YAML effect with NO `op_apply` verb, so
            // an op-only gate is structurally blind to them, which is the same
            // shape of blindness §4.1 records for per-copy-API batteries.
            let after_model = if tc.get("events").is_some() {
                run_gesture_model(tc)
            } else {
                run_operation_model(tc)
            };
            let after_json = <DocumentOps as OpWorld>::to_test_json(&after_model);

            let before = preservation_snapshot(&before_json);
            let after = preservation_snapshot(&after_json);
            assert_preservation_not_vacuous(
                name, tc, &before_json, &after_json, &before, &after);

            let pinned: Vec<(String, String)> = tc["expected_violations"]["rust"]
                .as_array()
                .expect("expected_violations.rust is an array")
                .iter()
                .map(|r| {
                    (
                        r["invariant"].as_str().expect("invariant").to_string(),
                        r["row"].as_str().expect("row").to_string(),
                    )
                })
                .collect();

            failures.extend(preservation_pin_report(
                name, &pinned, preservation_invariants_for(tc, &before, &after)));
        }

        assert!(
            failures.is_empty(),
            "preservation invariant gate: {} failure(s):\n  {}",
            failures.len(),
            failures.join("\n  ")
        );
    }

    /// Fold one vector's evaluated invariants against its PINS.
    ///
    /// Extracted so `preservation_pin_inversion` can drive it directly. The
    /// inversion arm below — a pinned violation that now HOLDS is a FAILURE —
    /// is the mechanism that stops a pin from rotting into a silent
    /// suppression, and it is exercised ZERO times by the shipped corpus,
    /// where every vector declares `expected_violations: []`. A mechanism no
    /// data exercises is one refactor away from being deleted by accident.
    fn preservation_pin_report(
        name: &str,
        pinned: &[(String, String)],
        results: Vec<InvResult>,
    ) -> Vec<String> {
        let mut failures = Vec::new();
        for (inv, result) in results {
            let pin = pinned.iter().find(|(p, _)| p == inv);
            match (pin, &result) {
                // Unpinned invariant that failed — the law is broken here.
                (None, Some(why)) => failures.push(format!("[{name}] {inv} VIOLATED: {why}")),
                // Pinned violation that no longer reproduces — the pin is
                // stale and must be deleted (this is what stops a pin from
                // rotting into a suppression).
                (Some((_, row)), None) => failures.push(format!(
                    "[{name}] {inv} is PINNED as a known violation ({row}) but now \
                     HOLDS — remove the pin from the vector"
                )),
                _ => {}
            }
        }
        failures
    }

    /// THE PIN INVERSION, as a truth table. Twin of Swift
    /// `preservationPinInversion`; the two assert the same four cells with the
    /// same strings, so the ports cannot drift on what a pin MEANS.
    #[test]
    fn preservation_pin_inversion() {
        let pin = vec![(
            "bystanders_unchanged".to_string(),
            "some/site.rs:1 — the row this pin cites".to_string(),
        )];
        let violated: Vec<InvResult> =
            vec![("bystanders_unchanged", Some("grp.mask: {...} -> <absent>".into()))];
        let holds: Vec<InvResult> = vec![("bystanders_unchanged", None)];

        // 1. UNPINNED + violated → reported as a violation.
        let out = preservation_pin_report("v", &[], violated.clone());
        assert_eq!(out.len(), 1, "unpinned violation must be reported: {out:?}");
        assert!(out[0].contains("bystanders_unchanged VIOLATED"), "{out:?}");

        // 2. PINNED + violated → silent; the pin is doing its job.
        assert!(
            preservation_pin_report("v", &pin, violated).is_empty(),
            "a pinned violation that still reproduces must be silent"
        );

        // 3. PINNED + holds → THE INVERSION. Repairing the site reds the gate
        //    until the pin is deleted.
        let out = preservation_pin_report("v", &pin, holds.clone());
        assert_eq!(out.len(), 1, "a repaired pinned site must red the gate: {out:?}");
        assert!(
            out[0].contains("is PINNED as a known violation")
                && out[0].contains("but now HOLDS")
                && out[0].contains("some/site.rs:1"),
            "the inversion must name the pin's own row: {out:?}"
        );

        // 4. UNPINNED + holds → silent, the ordinary green case.
        assert!(preservation_pin_report("v", &[], holds).is_empty());

        // 5. A pin on a DIFFERENT invariant does not suppress this one — the
        //    match is per-invariant, not per-vector.
        let other = vec![("id_survival".to_string(), "elsewhere".to_string())];
        let out = preservation_pin_report(
            "v", &other,
            vec![("bystanders_unchanged", Some("boom".into()))]);
        assert_eq!(out.len(), 1, "a pin must not suppress a sibling invariant: {out:?}");
    }

    /// `OpWorld` trait-level pin for the DOCUMENT world (OP_LOG.md §2 Fork 5 /
    /// §12). Proves `DocumentOps` is genuinely wired through the trait — apply a
    /// known op via `<DocumentOps as OpWorld>::apply` through the unified
    /// `run_ops_test` runner and confirm it produces the SAME canonical JSON as
    /// the direct `op_apply` + `document_to_test_json` path. Behavior-preserving
    /// by construction (the trait delegates to `op_apply`); this is the
    /// trait-level proof that the envelope is identical.
    #[test]
    fn op_world_document_envelope() {
        let setup = read_fixture("svg/two_rects.svg");
        let op = serde_json::json!({"op": "select_rect", "x": -5.0, "y": -5.0,
                                    "width": 55.0, "height": 55.0, "extend": false});

        // Path A: direct op_apply + serialize.
        let doc_a = svg_to_document(&setup);
        let mut model_a = Model::new(doc_a, None);
        model_a.begin_txn();
        crate::document::op_apply::op_apply(&mut model_a, &op)
            .expect("known-good select_rect op must apply Ok");
        model_a.commit_txn();
        let direct = document_to_test_json(model_a.document());

        // Path B: through the unified OpWorld runner.
        let doc_b = svg_to_document(&setup);
        let mut model_b = Model::new(doc_b, None);
        model_b.begin_txn();
        let via_trait = run_ops_test::<DocumentOps>(&mut model_b, std::slice::from_ref(&op));
        model_b.commit_txn();

        assert_eq!(direct, via_trait,
            "OpWorld document envelope diverged from direct op_apply path");
        assert!(!DocumentOps::verbs().is_empty(),
            "DocumentOps::verbs() must advertise the document vocabulary");
    }

    /// Canonical JSON of the Transaction journal (OP_LOG.md §10 item 4): pins
    /// the reserved causal/merge metadata (txn_id/name/actor/parent/lamport/
    /// label) + each op's verb and targets across apps. Fixed key order (sorted)
    /// + deterministic `txn-N` ids make it byte-shareable. ops carry the verb +
    /// targets only (not the flat params, which the operations fixtures already
    /// pin via the document gate).
    fn journal_to_test_json(journal: &[crate::document::op_log::Transaction]) -> String {
        fn opt(s: &Option<String>) -> String {
            match s {
                Some(v) => format!("\"{v}\""),
                None => "null".to_string(),
            }
        }
        let txns: Vec<String> = journal
            .iter()
            .map(|t| {
                let ops: Vec<String> = t
                    .ops
                    .iter()
                    .map(|o| {
                        let targets: Vec<String> =
                            o.targets.iter().map(|x| format!("\"{x}\"")).collect();
                        format!("{{\"op\":\"{}\",\"targets\":[{}]}}", o.op, targets.join(","))
                    })
                    .collect();
                format!(
                    "{{\"actor\":\"{}\",\"label\":{},\"lamport\":{},\"name\":{},\
                     \"ops\":[{}],\"parent\":{},\"txn_id\":\"{}\"}}",
                    t.actor,
                    opt(&t.label),
                    t.lamport,
                    opt(&t.name),
                    ops.join(","),
                    opt(&t.parent),
                    t.txn_id,
                )
            })
            .collect();
        format!("[{}]", txns.join(","))
    }

    fn assert_journal_metadata(tc: &serde_json::Value) {
        let model = run_operation_model(tc);
        let actual = journal_to_test_json(model.journal());
        let expected_file = tc["expected_journal_json"].as_str().unwrap();
        let expected = read_fixture(&format!("operations/{expected_file}"));
        let expected = expected.trim();
        if actual != expected {
            eprintln!("=== EXPECTED journal ===\n{expected}");
            eprintln!("=== ACTUAL journal ===\n{actual}");
            panic!("txn_metadata journal JSON mismatch");
        }
    }

    /// OP_LOG.md §10 item 4: the journal's causal/merge metadata serializes
    /// byte-identically across apps (deterministic txn-N counter + parent edge).
    #[test]
    fn journal_txn_metadata() {
        for fixture in ["operations/txn_metadata.json", "operations/txn_labels.json", "operations/txn_move_elements.json"] {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            for tc in tests.as_array().unwrap() {
                assert_journal_metadata(tc);
            }
        }
    }

    // ---------------------------------------------------------------
    // Agent proposals (docs/AGENT_API.md §3). The laws are RELATIONAL: a
    // case's `steps` must equal its `equals_steps` in the canonical document
    // AND in the journal with every `actor` blanked; the actors are then
    // checked on their own, so "accept equals hand" and "accept is attributed"
    // are two separate claims that can fail separately.
    // ---------------------------------------------------------------

    /// Run one proposal-law step list. Returns the model and, in order, the
    /// proposal ids each refused call named.
    fn run_proposal_steps(setup_svg: &str, steps: &[serde_json::Value]) -> (Model, Vec<String>) {
        let doc = svg_to_document(&read_fixture(&format!("svg/{setup_svg}")));
        let mut model = Model::new(doc, None);
        let mut refused = Vec::new();
        for step in steps {
            let obj = step.as_object().expect("a step is an object");
            assert_eq!(obj.len(), 1, "a step has exactly one verb: {step}");
            let (verb, arg) = obj.iter().next().unwrap();
            let outcome = match verb.as_str() {
                "txn" => {
                    model.begin_txn();
                    if let Some(name) = arg["name"].as_str() {
                        model.name_txn(name);
                    }
                    for op in arg["ops"].as_array().unwrap() {
                        apply_op(&mut model, op);
                    }
                    model.commit_txn();
                    Ok(())
                }
                "propose" => model
                    .propose(
                        arg["id"].as_str().unwrap(),
                        arg["actor"].as_str().unwrap(),
                        arg["name"].as_str().unwrap(),
                        arg["ops"].as_array().unwrap(),
                    )
                    .map_err(|e| (arg["id"].as_str().unwrap().to_string(), e)),
                "accept" => {
                    let id = arg.as_str().unwrap();
                    model.accept_proposal(id).map_err(|e| (id.to_string(), e))
                }
                "reject" => {
                    let id = arg.as_str().unwrap();
                    model.reject_proposal(id).map_err(|e| (id.to_string(), e))
                }
                "history" => {
                    match arg.as_str() {
                        Some("undo") => model.undo(),
                        Some("redo") => model.redo(),
                        other => panic!("unknown history directive: {other:?}"),
                    }
                    Ok(())
                }
                other => panic!("unknown proposal-law step verb: {other}"),
            };
            if let Err((id, _why)) = outcome {
                refused.push(id);
            }
        }
        (model, refused)
    }

    fn journal_without_actors(model: &Model) -> String {
        let mut journal = model.journal()[..model.journal_head()].to_vec();
        for t in &mut journal {
            t.actor = "-".to_string();
        }
        journal_to_test_json(&journal)
    }

    #[test]
    fn proposal_laws() {
        let tests: serde_json::Value =
            serde_json::from_str(&read_fixture("operations/proposal_laws.json")).unwrap();
        let cases = tests.as_array().unwrap();
        // Anti-vacuity: the law file is not empty, and every case below asserts.
        assert!(cases.len() >= 8, "proposal_laws.json has {} cases, expected >= 8", cases.len());
        for tc in cases {
            let name = tc["name"].as_str().unwrap();
            let setup = tc["setup_svg"].as_str().unwrap();
            let (model, refused) = run_proposal_steps(setup, tc["steps"].as_array().unwrap());
            let (hand, hand_refused) =
                run_proposal_steps(setup, tc["equals_steps"].as_array().unwrap());
            assert!(hand_refused.is_empty(), "{name}: equals_steps must not refuse");
            // A pending proposal shows on the canvas and is in no transaction,
            // so its document and its journal are compared against different
            // step lists: `journal_equals_steps` when given, else `equals_steps`.
            let journal_ref = match tc.get("journal_equals_steps").and_then(|v| v.as_array()) {
                Some(steps) => run_proposal_steps(setup, steps).0,
                None => run_proposal_steps(setup, tc["equals_steps"].as_array().unwrap()).0,
            };

            let actual = <DocumentOps as OpWorld>::to_test_json(&model);
            let expected = <DocumentOps as OpWorld>::to_test_json(&hand);
            assert_eq!(actual, expected, "{name}: document differs from equals_steps");
            assert_eq!(
                journal_without_actors(&model),
                journal_without_actors(&journal_ref),
                "{name}: journal differs from its reference steps (actors blanked)"
            );
            let actors: Vec<&str> = model.journal()[..model.journal_head()]
                .iter()
                .map(|t| t.actor.as_str())
                .collect();
            let want_actors: Vec<&str> = tc["expect_actors"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            assert_eq!(actors, want_actors, "{name}: journal actors");
            let want_refused: Vec<String> = tc["expect_refused"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            assert_eq!(refused, want_refused, "{name}: refused calls");
            let want_pending = tc
                .get("expect_pending")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str());
            assert_eq!(model.pending_proposal_id(), want_pending, "{name}: pending proposal");

            // checkpoint_equivalence (OP_LOG.md §6), extended: the journal
            // replays to the document WITHOUT the preview, because a preview
            // is not history.
            let replayed = replay_journal(setup, model.journal(), model.journal_head());
            let settled = Model::new(model.document_without_preview().clone(), None);
            assert_eq!(
                replayed,
                <DocumentOps as OpWorld>::to_test_json(&settled),
                "{name}: checkpoint_equivalence (journal replay vs the un-previewed document)"
            );
        }
    }

    // ---------------------------------------------------------------
    // Production op-capture cross-language fixture (OP_LOG.md §9,
    // Increment 3b-B). The 3b-B production logic already ships in Rust
    // (effects.rs `run_doc_effect` routing the three replay-safe verbs +
    // `run_effects` action-name stamping; controller::selection_to_ids; the
    // lazy `begin_txn`-excluding-`select_rect` drag-frame-hole fix in
    // op_apply). This section EXTRACTS the two #[cfg(test)] effects.rs proofs
    // into a SHARED, byte-pinnable fixture + goldens + harness so the
    // Swift/OCaml/Python ports have a golden to match byte-for-byte. The
    // harness drives the REAL `interpreter::effects::run_effects` (NOT the
    // hand-bracketed `apply_op` operations path) — that is the whole point:
    // it exercises the YAML→harness param translation (marquee corner coords
    // x1/y1/x2/y2/additive → x/y/width/height/extend), batch ownership /
    // single-transaction commit, action naming, and the lazy-begin hole fix.
    // ---------------------------------------------------------------

    /// Production-capture JOURNAL serializer VARIANT (OP_LOG.md §10 item 4).
    ///
    /// Distinct from `journal_to_test_json` (the txn_metadata serializer), which
    /// deliberately OMITS op params and pins txn_id/lamport/parent/actor. The
    /// production golden MUST instead pin the PARAM-TRANSLATION result (the
    /// marquee corners x1=-5,y1=-5,x2=50,y2=50 normalize to
    /// x=-5,y=-5,width=55,height=55,extend=false), so this variant emits, per
    /// transaction: `name`, and per op `{op, params, targets}` with `params`
    /// sorted-key + fixed-float canonicalized exactly like `document_to_test_json`
    /// (via `test_json::canonical_json_value`).
    ///
    /// `txn_id` is EXCLUDED — it is a live-entropy seam, non-deterministic
    /// per-app (live runs draw entropy), so it can never be byte-shared. The
    /// redundant `"op"` key inside the recorded `params` (op_apply records the
    /// full op value, verb included) is STRIPPED — the verb already lives in the
    /// op-level `op` field, and the golden's `params` shape is the pure payload
    /// the ports replay. `actor`/`parent`/`lamport` are OMITTED: this serializer
    /// pins only what the production-capture goldens are about (the translated
    /// ops + the action name); the causal metadata already has its own
    /// byte-stable golden (`txn_metadata_golden.json`) which this work leaves
    /// untouched.
    fn production_journal_to_test_json(
        journal: &[crate::document::op_log::Transaction],
    ) -> String {
        fn opt(s: &Option<String>) -> String {
            match s {
                Some(v) => format!("{v:?}"),
                None => "null".to_string(),
            }
        }
        let txns: Vec<String> = journal
            .iter()
            .map(|t| {
                let ops: Vec<String> = t
                    .ops
                    .iter()
                    .map(|o| {
                        // Strip the redundant top-level "op" key from params:
                        // op_apply records the FULL op value (verb included), but
                        // the verb already lives in the op-level `op` field, so
                        // the golden's `params` is the pure payload.
                        let mut params = o.params.clone();
                        if let serde_json::Value::Object(map) = &mut params {
                            map.remove("op");
                        }
                        let targets: Vec<String> =
                            o.targets.iter().map(|x| format!("{x:?}")).collect();
                        format!(
                            "{{\"op\":{:?},\"params\":{},\"targets\":[{}]}}",
                            o.op,
                            crate::geometry::test_json::canonical_json_value(&params),
                            targets.join(","),
                        )
                    })
                    .collect();
                format!(
                    "{{\"name\":{},\"ops\":[{}]}}",
                    opt(&t.name),
                    ops.join(","),
                )
            })
            .collect();
        format!("[{}]", txns.join(","))
    }

    /// Canonical JSON of an evaluated `PolygonSet` (a list of rings, each a list
    /// of (x,y) points), using the SAME fixed-float canonicalization as
    /// `document_to_test_json` so the re-derived geometry golden is byte-shareable
    /// across apps. Pins the re-derived OUTPUT of the production-captured recipe
    /// against the EDITED source (the liveness payoff), not the recipe shape.
    fn polygon_set_to_test_json(ps: &[Vec<(f64, f64)>]) -> String {
        let rings: Vec<String> = ps
            .iter()
            .map(|ring| {
                let pts: Vec<String> = ring
                    .iter()
                    .map(|&(x, y)| {
                        format!(
                            "[{},{}]",
                            crate::geometry::test_json::canonical_json_value(
                                &serde_json::json!(x)),
                            crate::geometry::test_json::canonical_json_value(
                                &serde_json::json!(y)),
                        )
                    })
                    .collect();
                format!("[{}]", pts.join(","))
            })
            .collect();
        format!("[{}]", rings.join(","))
    }

    /// Build the fresh Model a production-capture fixture's `setup_svg` defines.
    fn production_model(fixture: &serde_json::Value) -> Model {
        let setup_svg =
            read_fixture(fixture["setup_svg"].as_str().expect("setup_svg"));
        Model::new(svg_to_document(&setup_svg), None)
    }

    /// Run every `run_effects` batch a production-capture fixture defines through
    /// the REAL production interpreter, stamping the fixture's `action_name`.
    ///
    /// Supports both fixture shapes:
    ///   - `effect_batch: [...]` — ONE run_effects call (the eye_demo
    ///     select→copy→move demonstration, committing one named transaction).
    ///   - `frames: [[...], [...]]` — MULTIPLE separate run_effects calls (the
    ///     drag-frame-hole closure: frame 1 = snapshot+select+translate,
    ///     frame 2 = a BARE translate with NO snapshot). Each frame is a
    ///     distinct batch, so each commits its own named transaction — the one
    ///     scenario the test-path operations corpus structurally cannot reach.
    fn run_production_batches(fixture: &serde_json::Value, model: &mut Model) {
        use crate::interpreter::effects::run_effects;
        use crate::interpreter::state_store::StateStore;
        let action_name = fixture["action_name"].as_str();
        let parse_batch = |v: &serde_json::Value| -> Vec<serde_json::Value> {
            v.as_array().expect("a batch is an array of effects").clone()
        };
        let mut store = StateStore::new();
        if let Some(batch) = fixture.get("effect_batch") {
            let effects = parse_batch(batch);
            run_effects(
                &effects, &serde_json::json!({}), &mut store,
                Some(model), None, None, action_name);
        } else if let Some(frames) = fixture.get("frames").and_then(|v| v.as_array()) {
            for frame in frames {
                let effects = parse_batch(frame);
                run_effects(
                    &effects, &serde_json::json!({}), &mut store,
                    Some(model), None, None, action_name);
            }
        } else {
            panic!("production-capture fixture has neither effect_batch nor frames");
        }
    }

    /// Re-derive the recorded element's output against the EDITED source and
    /// return its canonical PolygonSet JSON.
    ///
    /// Lifts the LAST committed transaction's op segment (the production journal
    /// segment), runs `capture_recipe` to normalize it into an input-addressed
    /// recipe, wraps it in a `RecordedElem`, then `evaluate_with` it over a
    /// resolver that returns the EDITED source (the fixture's
    /// `recorded.edit_source` applies `set:{x:..}` to the source SVG).
    ///
    /// NOTE — the SVG px→pt unit conversion (96/72 = ×0.75) bakes into the
    /// re-derived bbox: editing the source `eye` to x=100 (px) maps to x=75 (pt)
    /// with w=10px→7.5pt; copy(dx=0)+translate(+50) → the derived bbox spans
    /// x in [125, 132.5] (pt). The derivative FOLLOWED the edit (capture-time
    /// source was x=0 → would have been [50,57.5]) — that is the whole point of
    /// liveness, and it is what this golden pins.
    fn rederive_recorded_output(
        fixture: &serde_json::Value,
        journal: &[crate::document::op_log::Transaction],
    ) -> String {
        use crate::geometry::live::{
            capture_recipe, ElementRef, ElementResolver, RecordedElem,
        };
        use crate::geometry::element::CommonProps;
        use std::rc::Rc;

        let segment = journal.last().expect("a committed transaction").ops.clone();
        let (recipe, inputs) = capture_recipe(&segment);

        let mut common = CommonProps::default();
        common.id = Some("rec".into());
        let recorded = RecordedElem::new(
            recipe,
            inputs.iter().cloned().map(ElementRef).collect(),
            common,
        );

        // Apply the fixture's edit to the source SVG, parse, and resolve the
        // edited element by id.
        let rec = &fixture["recorded"];
        let edit = &rec["edit_source"];
        let edit_id = edit["id"].as_str().expect("edit_source.id");
        let setup_svg =
            read_fixture(fixture["setup_svg"].as_str().expect("setup_svg"));
        // The eye_demo edit sets x=100; mirror the effects.rs proof's textual
        // edit (replace x="0" y="0" → x="100" y="0") so the parse is identical.
        let new_x = edit["set"]["x"].as_f64().expect("edit_source.set.x");
        let edited_svg = setup_svg.replace(
            r#"x="0" y="0""#, &format!(r#"x="{}" y="0""#, new_x as i64));
        let edited_doc = svg_to_document(&edited_svg);
        // The edited source is layers[0].children[0].
        let edited_el = edited_doc
            .get_element(&vec![0, 0])
            .expect("edited source element")
            .clone();

        struct OneResolver {
            id: String,
            el: Rc<crate::geometry::element::Element>,
        }
        impl ElementResolver for OneResolver {
            fn resolve(
                &self, id: &ElementRef,
            ) -> Option<Rc<crate::geometry::element::Element>> {
                if id.0 == self.id { Some(self.el.clone()) } else { None }
            }
        }
        let resolver = OneResolver { id: edit_id.to_string(), el: Rc::new(edited_el) };
        let mut visiting = std::collections::BTreeSet::new();
        let ps = recorded.evaluate_with(&resolver, &mut visiting).anchors();
        polygon_set_to_test_json(&ps)
    }

    /// Reusable production-capture harness (OP_LOG.md §9, Increment 3b-B). Loads
    /// the fixture, drives the REAL `run_effects` over `setup_svg`, then asserts:
    ///  (a) `production_journal_to_test_json` == `expected_journal_json`
    ///      (pins the translated ops + the action name);
    ///  (b) the `checkpoint_equivalence` replay (OP_LOG.md §6): replaying the
    ///      journal ops via `op_apply` from `setup_svg` is byte-identical BOTH to
    ///      `expected_document_json` AND to the live snapshot-path document;
    ///  (c) the recorded re-derivation (when the fixture declares `recorded`)
    ///      == `expected_output_json`;
    ///  (d) a SCOPED completeness assert (OP_LOG.md §9): EVERY committed
    ///      production transaction's `ops` is non-empty (the production path here
    ///      MUST emit ops — NOT a global commit_txn invariant; the other ~30
    ///      verbs legitimately still emit empty ops).
    fn run_production_batch_fixture(fixture_path: &str) {
        let json_str = read_fixture(fixture_path);
        let fx: serde_json::Value =
            serde_json::from_str(&json_str).expect("parse production-capture fixture");
        let name = fx["name"].as_str().unwrap_or(fixture_path);

        // Drive the REAL production interpreter.
        let mut model = production_model(&fx);
        run_production_batches(&fx, &mut model);

        // (a) journal serialization == golden.
        let actual_journal = production_journal_to_test_json(model.journal());
        let expected_journal =
            read_fixture(fx["expected_journal_json"].as_str().expect("expected_journal_json"));
        let expected_journal = expected_journal.trim();
        if actual_journal != expected_journal {
            eprintln!("=== EXPECTED journal ({name}) ===\n{expected_journal}");
            eprintln!("=== ACTUAL journal ({name}) ===\n{actual_journal}");
            panic!("production-capture journal JSON mismatch for '{name}'");
        }

        // Snapshot-path document (the live result of run_effects).
        let snapshot_doc = document_to_test_json(model.document());

        // (b) checkpoint_equivalence: replay the WHOLE journal via op_apply from
        // a fresh setup, byte-compare to BOTH the expected_document golden AND
        // the live snapshot-path document.
        let mut replay = production_model(&fx);
        for txn in model.journal() {
            for op in &txn.ops {
                crate::document::op_apply::op_apply(&mut replay, &op.params)
                    .expect("journal replay: journals only contain succeeded ops");
            }
        }
        let replay_doc = document_to_test_json(replay.document());
        let expected_doc =
            read_fixture(fx["expected_document_json"].as_str().expect("expected_document_json"));
        let expected_doc = expected_doc.trim();
        if replay_doc != snapshot_doc {
            eprintln!("=== checkpoint_equivalence GATE FAILED ({name}) ===");
            eprintln!("--- snapshot path ---\n{snapshot_doc}");
            eprintln!("--- journal replay ---\n{replay_doc}");
            panic!("checkpoint_equivalence: journal replay != snapshot path for '{name}'");
        }
        if replay_doc != expected_doc {
            eprintln!("=== EXPECTED doc ({name}) ===\n{expected_doc}");
            eprintln!("=== ACTUAL doc ({name}) ===\n{replay_doc}");
            panic!("production-capture document JSON mismatch for '{name}'");
        }

        // (c) recorded re-derivation against the edited source == golden.
        if fx.get("recorded").is_some() {
            let actual_out = rederive_recorded_output(&fx, model.journal());
            let expected_out = read_fixture(
                fx["recorded"]["expected_output_json"].as_str().expect("expected_output_json"));
            let expected_out = expected_out.trim();
            if actual_out != expected_out {
                eprintln!("=== EXPECTED rederived ({name}) ===\n{expected_out}");
                eprintln!("=== ACTUAL rederived ({name}) ===\n{actual_out}");
                panic!("production-capture re-derivation mismatch for '{name}'");
            }
        }

        // (d) scoped completeness assert: every committed production transaction
        // emits ops (the production path here is NOT named-but-op-less).
        assert!(!model.journal().is_empty(),
            "production batch committed at least one transaction ({name})");
        for (i, txn) in model.journal().iter().enumerate() {
            assert!(!txn.ops.is_empty(),
                "production txn {i} emits ops (3b-B completeness, {name})");
        }
    }

    /// Bootstrap: generate the production-capture goldens from the real
    /// production path. Run with:
    ///   cargo test generate_production_capture_goldens -- --ignored --nocapture
    /// Rust is the source of truth for the canonical shape; the sibling apps
    /// match these goldens byte-for-byte.
    #[test]
    #[ignore]
    fn generate_production_capture_goldens() {
        for fixture_path in [
            "production_capture/eye_demo.json",
            "production_capture/eye_demo_bare_frame.json",
        ] {
            let json_str = read_fixture(fixture_path);
            let fx: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            let mut model = production_model(&fx);
            run_production_batches(&fx, &mut model);

            let journal = production_journal_to_test_json(model.journal());
            let jpath = format!(
                "{}/{}", FIXTURES, fx["expected_journal_json"].as_str().unwrap());
            std::fs::write(&jpath, &journal).unwrap();
            eprintln!("Generated {jpath}\n{journal}");

            // Document golden = the journal-replay document (== snapshot path,
            // gated below).
            let mut replay = production_model(&fx);
            for txn in model.journal() {
                for op in &txn.ops {
                    crate::document::op_apply::op_apply(&mut replay, &op.params)
                    .expect("journal replay: journals only contain succeeded ops");
                }
            }
            let doc = document_to_test_json(replay.document());
            let dpath = format!(
                "{}/{}", FIXTURES, fx["expected_document_json"].as_str().unwrap());
            std::fs::write(&dpath, &doc).unwrap();
            eprintln!("Generated {dpath}\n{doc}");

            if fx.get("recorded").is_some() {
                let out = rederive_recorded_output(&fx, model.journal());
                let opath = format!(
                    "{}/{}", FIXTURES,
                    fx["recorded"]["expected_output_json"].as_str().unwrap());
                std::fs::write(&opath, &out).unwrap();
                eprintln!("Generated {opath}\n{out}");
            }
        }
    }

    /// Production op-capture eye demo (OP_LOG.md §9): marquee-select → copy →
    /// move, driven through the REAL run_effects, pins the translated journal,
    /// the checkpoint-equivalent document, and the live re-derivation.
    #[test]
    fn production_capture_eye_demo() {
        run_production_batch_fixture("production_capture/eye_demo.json");
    }

    /// Production op-capture drag-frame-hole closure (OP_LOG.md §9): two SEPARATE
    /// run_effects batches — frame 1 (snapshot+select+translate) and a BARE
    /// frame 2 (translate, NO snapshot) — both commit NAMED transactions that
    /// journal their move_selection op. The one scenario the test-path
    /// operations corpus structurally cannot reach.
    #[test]
    fn production_capture_eye_demo_bare_frame() {
        run_production_batch_fixture("production_capture/eye_demo_bare_frame.json");
    }

    // ---------------------------------------------------------------
    // Coalescing at the commit (OP_LOG.md §9 follow-up): `Model::commit_txn`
    // folds ADJACENT move transactions of one selection, under one name, into
    // ONE summed-delta translate and one undo step. A run of nudges is the live
    // case; a drag's frames were too until a gesture held its transaction to
    // the release (row 526), and these fixtures still spell the frames that
    // way. The txns-form below commits each frame SEPARATELY, so the SECOND
    // commit triggers coalescing into the first.
    // ---------------------------------------------------------------

    /// The dx/dy of a journal transaction's LAST op (the move being summed).
    fn last_op_delta(txn: &crate::document::op_log::Transaction) -> (f64, f64) {
        let op = txn.ops.last().expect("txn has at least one op");
        (
            op.params.get("dx").and_then(|v| v.as_f64()).unwrap_or(0.0),
            op.params.get("dy").and_then(|v| v.as_f64()).unwrap_or(0.0),
        )
    }

    /// Drive a coalescing fixture (txns-form, each frame committed separately)
    /// and assert the post-coalesce journal shape + undo-step lock-step:
    ///  - the journal collapsed to `expect_journal_txns` transactions;
    ///  - the tip txn's op list is `expect_journal_ops` long (when declared);
    ///  - the tip txn's last move op carries the SUMMED delta (when declared);
    ///  - the undo stack and journal cursor are in lock-step
    ///    (`journal_head == expect_undo_steps`), and undoing exactly that many
    ///    times drains both back to the origin (`can_undo()` false,
    ///    `journal_head == 0`) — i.e. ONE undo reverts a whole coalesced drag.
    fn assert_drag_coalesce(tc: &serde_json::Value) {
        let name = tc["name"].as_str().unwrap();
        let mut model = run_operation_model(tc);

        let expect_txns = tc["expect_journal_txns"].as_u64().unwrap() as usize;
        assert_eq!(
            model.journal().len(), expect_txns,
            "[{name}] journal txn count: expected {expect_txns}, got {}",
            model.journal().len());

        if let Some(ops) = tc.get("expect_journal_ops").and_then(|v| v.as_u64()) {
            let tip = model.journal().last().expect("a tip txn");
            assert_eq!(
                tip.ops.len(), ops as usize,
                "[{name}] tip txn op count: expected {ops}, got {}", tip.ops.len());
        }
        if let Some(dx) = tc.get("expect_last_move_dx").and_then(|v| v.as_f64()) {
            let dy = tc.get("expect_last_move_dy").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let (gdx, gdy) = last_op_delta(model.journal().last().unwrap());
            assert_eq!((gdx, gdy), (dx, dy),
                "[{name}] summed delta: expected ({dx},{dy}), got ({gdx},{gdy})");
        }

        // Undo-step lock-step: journal cursor == undo depth == declared steps.
        let steps = tc["expect_undo_steps"].as_u64().unwrap() as usize;
        assert_eq!(model.journal_head(), steps,
            "[{name}] journal_head (== undo steps): expected {steps}, got {}",
            model.journal_head());
        for i in 0..steps {
            assert!(model.can_undo(), "[{name}] expected to undo step {i}");
            model.undo();
        }
        assert!(!model.can_undo(),
            "[{name}] after {steps} undos the undo stack must be empty (lock-step)");
        assert_eq!(model.journal_head(), 0,
            "[{name}] after {steps} undos the journal cursor must be at the origin");
    }

    /// (a)/(c)-twin coalescing pins + (c)-via-name/copy break pins, driven from
    /// the shared `drag_coalesce.json` fixture (txns-form, cross-language).
    #[test]
    fn drag_coalesce() {
        let json_str = read_fixture("operations/drag_coalesce.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        for tc in tests.as_array().unwrap() {
            assert_drag_coalesce(tc);
        }
    }

    /// (b) NET-ZERO whole-drag: a same-name same-target run that sums to (0,0)
    /// AND round-trips the document leaves NO journal entry and NO undo step.
    ///
    /// The selection is pre-established OUT OF BAND (non-undoable
    /// `Controller::select_rect`, journaling nothing) so the two move frames are
    /// the ONLY journaled transactions — and after the net-zero drop the journal
    /// is genuinely EMPTY and the document is byte-identical to pre-drag.
    #[test]
    fn drag_coalesce_net_zero() {
        use crate::document::controller::Controller;
        let setup = read_fixture("svg/eye.svg");
        let mut model = Model::new(svg_to_document(&setup), None);

        // Pre-select the eye out of band (no journal entry, no undo step).
        Controller::select_rect(&mut model, -5.0, -5.0, 55.0, 55.0, false);
        let pre_drag = document_to_test_json(model.document());
        assert!(model.journal().is_empty(),
            "out-of-band select must not journal");
        assert!(!model.can_undo(), "out-of-band select must not push an undo step");

        // Frame 1: move dx:5 (commits one txn into the empty journal).
        model.begin_txn();
        model.name_txn("selection on_mousemove");
        apply_op(&mut model, &serde_json::json!({"op": "move_selection", "dx": 5, "dy": 0}));
        model.commit_txn();
        assert_eq!(model.journal().len(), 1, "frame 1 journals one txn");
        assert!(model.can_undo(), "frame 1 pushes one undo step");

        // Frame 2: move dx:-5 (same name, same target) -> net (0,0) round-trip.
        model.begin_txn();
        model.name_txn("selection on_mousemove");
        apply_op(&mut model, &serde_json::json!({"op": "move_selection", "dx": -5, "dy": 0}));
        model.commit_txn();

        assert!(model.journal().is_empty(),
            "net-zero whole-drag must leave NO journal entry, got {} txns",
            model.journal().len());
        assert_eq!(model.journal_head(), 0, "net-zero whole-drag leaves cursor at origin");
        assert!(!model.can_undo(),
            "net-zero whole-drag must leave NO undo step (no-op rule across the run)");
        assert_eq!(document_to_test_json(model.document()), pre_drag,
            "net-zero whole-drag must restore the pre-drag document byte-for-byte");
    }

    /// (c) TARGET break (predicate c proper): two ADJACENT single-op move frames
    /// whose target sets differ do NOT coalesce. The selection is changed OUT OF
    /// BAND between the frames (so each frame is a single-op move txn, isolating
    /// the target-mismatch predicate from the op-count predicate), proving the
    /// run breaks and stays TWO distinct undo steps.
    #[test]
    fn drag_coalesce_target_break() {
        use crate::document::controller::Controller;
        use crate::document::document::ElementSelection;
        let setup = read_fixture("svg/two_ided_rects.svg");
        let mut model = Model::new(svg_to_document(&setup), None);

        // Select element "a" (path [0,0]) out of band.
        Controller::set_selection(&mut model, vec![ElementSelection::all(vec![0, 0])]);

        // Frame 1: move "a".
        model.begin_txn();
        model.name_txn("selection on_mousemove");
        apply_op(&mut model, &serde_json::json!({"op": "move_selection", "dx": 5, "dy": 0}));
        model.commit_txn();
        assert_eq!(model.journal().len(), 1);
        assert_eq!(model.journal()[0].ops[0].targets, vec!["a".to_string()],
            "frame 1 targets element a");

        // Change selection to "b" (path [0,1]) out of band — a DIFFERENT target.
        Controller::set_selection(&mut model, vec![ElementSelection::all(vec![0, 1])]);

        // Frame 2: a single-op move on "b". Same name, same verb, but the
        // target set differs ([a] vs [b]) -> predicate (c) fails -> NO coalesce.
        model.begin_txn();
        model.name_txn("selection on_mousemove");
        apply_op(&mut model, &serde_json::json!({"op": "move_selection", "dx": 7, "dy": 0}));
        model.commit_txn();

        assert_eq!(model.journal().len(), 2,
            "different target must NOT coalesce -> two distinct txns");
        assert_eq!(model.journal()[1].ops[0].targets, vec!["b".to_string()],
            "frame 2 targets element b");
        assert_eq!(model.journal_head(), 2, "two distinct undo steps (lock-step)");
        // Both moves are single-op, single-target additive translates of the
        // SAME verb/name — only the TARGET differs — so this isolates predicate
        // (c) from the op-count and verb predicates.
        let (dx0, _) = last_op_delta(&model.journal()[0]);
        let (dx1, _) = last_op_delta(&model.journal()[1]);
        assert_eq!((dx0, dx1), (5.0, 7.0),
            "deltas stay separate (5 and 7), not summed");
    }

    /// (guard) TIP guard (predicate `journal_head == op_journal.len()`): a
    /// coalescable move frame committed AFTER an undo — when the journal cursor
    /// sits BEHIND the tip (`journal_head < len`) — must NOT merge into the
    /// about-to-be-truncated redo tail. It must take the normal truncate/append
    /// path: the redo tail is discarded and the new frame lands as its OWN txn
    /// with its OWN delta (never summed into the stale tail).
    ///
    /// This is the ONLY test that drives `commit_txn` with `journal_head < len`
    /// for a coalescable move, so it is the sole signal for the TIP guard:
    /// without it, regressing the guard (e.g. `if false && ...`) is invisible to
    /// the suite because the merge target is unconditionally `op_journal.last()`
    /// — a regressed guard would silently fuse this frame's delta into a redo-tail
    /// txn that is about to be truncated, corrupting history.
    #[test]
    fn drag_coalesce_post_undo_no_merge() {
        use crate::document::controller::Controller;
        use crate::document::document::ElementSelection;
        let setup = read_fixture("svg/two_ided_rects.svg");
        let mut model = Model::new(svg_to_document(&setup), None);

        // Select element "a" (path [0,0]) out of band (no journal entry).
        Controller::set_selection(&mut model, vec![ElementSelection::all(vec![0, 0])]);

        // Frame 1: a coalescable move (dx:5). Commits one txn at the tip.
        model.begin_txn();
        model.name_txn("selection on_mousemove");
        apply_op(&mut model, &serde_json::json!({"op": "move_selection", "dx": 5, "dy": 0}));
        model.commit_txn();
        assert_eq!(model.journal().len(), 1, "frame 1 journals one txn");
        assert_eq!(model.journal_head(), 1, "cursor at the tip after frame 1");

        // Undo frame 1: cursor moves BEHIND the tip (journal_head 0 < len 1) and
        // a redo entry is staged. This is the guard's scenario.
        model.undo();
        assert_eq!(model.journal_head(), 0, "undo moved the cursor behind the tip");
        assert_eq!(model.journal().len(), 1, "the undone txn is still the redo tail");
        assert!(model.can_redo(), "frame 1 is available to redo");

        // Frame 2: a SAME name / SAME target / SAME verb coalescable move (dx:11)
        // — every predicate (a)-(e) holds EXCEPT the TIP guard, which fails
        // (journal_head 0 != len 1). So it must NOT coalesce: the normal path
        // truncates the redo tail and appends frame 2 as its own txn.
        model.begin_txn();
        model.name_txn("selection on_mousemove");
        apply_op(&mut model, &serde_json::json!({"op": "move_selection", "dx": 11, "dy": 0}));
        model.commit_txn();

        // Normal truncate/append ran: redo tail discarded, frame 2 appended fresh.
        assert_eq!(model.journal().len(), 1,
            "post-undo frame must truncate+append (one txn), NOT merge into the redo tail");
        assert_eq!(model.journal_head(), 1, "cursor advanced to the new tip (lock-step)");
        assert!(!model.can_redo(), "a new edit discards the redo tail");
        // The decisive guard signal: the surviving txn carries frame 2's delta
        // ALONE (11), never frame 1's (5) summed in (16). A regressed guard would
        // have merged into the stale tail and produced 16.
        let (dx, _) = last_op_delta(&model.journal()[0]);
        assert_eq!(dx, 11.0,
            "surviving txn carries frame 2's delta alone (11), not summed with the \
             discarded tail (would be 16) — proves the TIP guard blocked the merge");
        // And undoing the single surviving step drains the journal in lock-step.
        model.undo();
        assert_eq!(model.journal_head(), 0, "one undo drains the single post-undo step");
        assert!(!model.can_undo(), "no further undo steps");
    }

    /// The canonical recorded-live-element document (RECORDED_ELEMENTS.md): a
    /// recorded element whose recipe copies its input "eye" and translates the
    /// copy +50x. Built identically in every app's harness, so its
    /// document_to_test_json serialization (the recipe + inputs) is the
    /// cross-language pin.
    fn recorded_canonical_document() -> crate::document::document::Document {
        use crate::document::op_log::PrimitiveOp;
        use crate::geometry::element::{CommonProps, Element, LayerElem};
        use crate::geometry::live::{ElementRef, LiveVariant, RecordedElem};
        use std::rc::Rc;
        let recipe = vec![
            PrimitiveOp { op: "copy".into(),
                params: serde_json::json!({"from": ["eye"], "dx": 0.0, "dy": 0.0}),
                targets: vec![] },
            PrimitiveOp { op: "translate".into(),
                params: serde_json::json!({"ids": ["$0"], "dx": 50.0, "dy": 0.0}),
                targets: vec![] },
        ];
        let mut common = CommonProps::default();
        common.id = Some("rec".into());
        let rec = RecordedElem::new(recipe, vec![ElementRef("eye".into())], common);
        let layer = Element::Layer(LayerElem {
            children: vec![Rc::new(Element::Live(LiveVariant::Recorded(rec)))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
            color: None, prints: true,
        });
        crate::document::document::Document {
            layers: vec![layer], artboards: vec![], ..Default::default()
        }
    }

    /// The canonical TRANSFORMED document (council 2026-10-16, ruling 4): an
    /// OFF 200 % x 300 % wrapper of a named, stroked, rotated rect, inside an ON
    /// shear wrapper that carries its own id, name, opacity and transform. Built
    /// identically in each port's harness. Mirrors JasSwift
    /// `transformedCanonicalDocument`.
    fn transformed_canonical_document() -> crate::document::document::Document {
        use crate::geometry::element::{
            Color, CommonProps, Element, Fill, LayerElem, RectElem, Stroke, Transform,
        };
        use crate::geometry::live::{LiveVariant, TransformedElem};
        use std::rc::Rc;
        let rect = Element::Rect(RectElem {
            x: 1.0, y: 2.0, width: 10.0, height: 5.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))),
            stroke: Some(Stroke::new(Color::rgb(0.0, 0.0, 0.0), 1.0)),
            common: CommonProps {
                id: Some("r".into()), name: Some("box".into()),
                transform: Some(Transform::rotate(30.0)), ..CommonProps::default()
            },
            fill_gradient: None, stroke_gradient: None,
        });
        let off = TransformedElem::new(Rc::new(rect), Transform::scale(2.0, 3.0), false);
        let mut on = TransformedElem::new(
            Rc::new(Element::Live(LiveVariant::Transformed(off))), Transform::shear(0.25, 0.0), true);
        on.common = CommonProps {
            id: Some("w".into()), name: Some("scaled".into()), opacity: 0.5,
            transform: Some(Transform::translate(5.0, 7.0)), ..CommonProps::default()
        };
        let layer = Element::Layer(LayerElem {
            children: vec![Rc::new(Element::Live(LiveVariant::Transformed(on)))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
            color: None, prints: true,
        });
        crate::document::document::Document {
            layers: vec![layer], artboards: vec![], ..Default::default()
        }
    }

    /// Cross-language pin: a nested Transformed wrapper serializes
    /// byte-identically in both active ports, through test JSON.
    #[test]
    fn transformed_cross_language() {
        let actual = document_to_test_json(&transformed_canonical_document());
        let expected = read_fixture("operations/transformed_nested.json");
        let expected = expected.trim();
        if actual != expected {
            eprintln!("=== EXPECTED ===\n{expected}\n=== ACTUAL ===\n{actual}");
            panic!("transformed cross-language serialization mismatch");
        }
    }

    /// Cross-language pin (RECORDED_ELEMENTS.md §8): a recorded element's recipe
    /// + inputs serialize byte-identically across the four native apps.
    #[test]
    fn recorded_cross_language() {
        let actual = document_to_test_json(&recorded_canonical_document());
        let expected = read_fixture("operations/recorded_eye.json");
        let expected = expected.trim();
        if actual != expected {
            eprintln!("=== EXPECTED ===\n{expected}\n=== ACTUAL ===\n{actual}");
            panic!("recorded cross-language serialization mismatch");
        }
    }

    #[test]
    fn operation_select_and_move() {
        run_operation_fixture("operations/select_and_move.json");
    }

    /// S-3, THE MOVE LAW, cross-language: a `move_selection` delta is DOCUMENT
    /// space, so a TRANSFORMED element must end up displaced by exactly that
    /// delta on the page — which means its LOCAL coordinates must change by
    /// something else. Twin: `JasSwift` `operationMoveTransformAware`.
    ///
    /// ⚠️ WHAT THIS GATES, STATED NARROWLY: the two ports agreeing BYTE FOR
    /// BYTE. It is not an independent oracle for the law — both goldens were
    /// derived from a run, which is what the corpus family is for
    /// (`required_consumers: [rust, swift]`, `port_symmetry: true`). The LAW
    /// is gated by the unit arms in `document/controller.rs`, which measure
    /// the document-space bbox origin against the delta. Two checks, two
    /// different claims; neither substitutes for the other.
    #[test]
    fn operation_move_transform_aware() {
        run_operation_fixture("operations/move_transform_aware.json");
    }

    /// OP_LOG.md §5 Fork 4 / 3c-1 — the id-primary op-addressing flip. The fixture
    /// carries TWO cases on the SAME `eye.svg` pointing at the SAME golden:
    ///   - `selrel_move_eye`  : `[select_rect, move_selection]` (selection-relative)
    ///   - `id_primary_move_eye`: `[select_by_ids, move_by_ids]` (id-primary)
    /// Both must produce a BYTE-IDENTICAL document AND selection (the golden is
    /// shared), which proves the id-primary verbs replay to the same document+
    /// selection as the selection-relative pair — the byte-gate reconciliation.
    /// The unchanged `checkpoint_equivalence` gate (run per case by
    /// `assert_operation_test`) additionally proves each journals a replay-safe
    /// segment. The id-primary verb reads its operand ids from its OWN params, so
    /// snapshot and replay apply identical operands (the §7 determinism rule).
    #[test]
    fn operation_id_primary_move() {
        run_operation_fixture("operations/id_primary_move.json");
    }

    /// OP_LOG.md §5 Fork 4 / 3c-1 — the id-primary copy verb. Same shared-golden
    /// shape as `operation_id_primary_move`: `[select_rect, copy_selection]` and
    /// `[select_by_ids, copy_by_ids]` produce a byte-identical document (the copy
    /// is born id-less on BOTH paths) AND selection.
    #[test]
    fn operation_id_primary_copy() {
        run_operation_fixture("operations/id_primary_copy.json");
    }

    /// 3c-1 determinism check (OP_LOG.md §7): an id-primary op reads its operand
    /// ids from its OWN params, NEVER from `doc.selection`, so it applies the SAME
    /// operands regardless of the ambient selection. Drive `move_by_ids{["eye"]}`
    /// with a DELIBERATELY WRONG ambient selection (the whole layer pre-selected)
    /// and confirm the result still equals the shared golden — i.e. the op ignored
    /// the ambient selection and moved exactly the operand named in its params.
    #[test]
    fn id_primary_move_reads_operand_from_params_not_selection() {
        use crate::document::document::ElementSelection;
        use crate::document::controller::Controller;
        let setup_svg = read_fixture("svg/eye.svg");
        let mut model = Model::new(svg_to_document(&setup_svg), None);
        // Poison the ambient selection with an unrelated path — an op that
        // inferred its operand from doc.selection would act on the wrong thing.
        Controller::set_selection(&mut model, vec![ElementSelection::all(vec![0])]);
        model.begin_txn();
        apply_op(&mut model, &serde_json::json!(
            { "op": "select_by_ids", "ids": ["eye"] }));
        apply_op(&mut model, &serde_json::json!(
            { "op": "move_by_ids", "ids": ["eye"], "dx": 50, "dy": 0 }));
        model.commit_txn();
        let actual = document_to_test_json(model.document());
        let expected = read_fixture("operations/id_primary_move_eye.json");
        assert_eq!(actual, expected.trim(),
            "id-primary move read its operand from params, not the ambient selection");

        // Snapshot==replay even though the snapshot ran with a poisoned ambient
        // selection: the journaled ops carry their own operands, so a fresh replay
        // (no ambient selection) reproduces the document byte-identically.
        let replayed = replay_journal("eye.svg", model.journal(), model.journal_head());
        assert_eq!(replayed, actual,
            "id-primary op applies identical operands on snapshot and replay");
    }

    /// 3c-1 EYE-DEMO RE-DERIVATION PIN (the load-bearing payoff): run a FAITHFUL
    /// id-primary journal segment `[select_by_ids, copy_by_ids]` through the SHARED
    /// dispatcher (so it is a real, byte-gated, replayable journal segment),
    /// normalize the committed segment to a `RecordedElem` via the now-pass-through
    /// `capture_recipe`, edit the SOURCE input, re-derive, and confirm the output
    /// TRACKS the edited source. The recipe survives source edits with NO selection
    /// dependency — the operand ids came from the op params (`from:["eye"]`), never
    /// from a select op's resolved selection. Reuses the existing eye-demo golden
    /// (`eye_demo_rederived.json`): `copy_by_ids{dx:50}` captures to `copy{dx:50}`,
    /// whose re-derivation against the edited source (eye→x=100px) is byte-identical
    /// to the selection-relative demo's copy(0)+translate(50) net offset.
    #[test]
    fn id_primary_capture_recipe_rederives_on_source_edit() {
        use crate::geometry::live::{
            capture_recipe, ElementRef, ElementResolver, RecordedElem,
        };
        use crate::geometry::element::CommonProps;
        use std::rc::Rc;

        // A faithful id-primary demonstration: select the eye, copy it +50.
        // This is a REAL journal segment op_apply replays byte-identically (it is
        // the id_primary_copy fixture's id-primary case).
        let setup_svg = read_fixture("svg/eye.svg");
        let mut model = Model::new(svg_to_document(&setup_svg), None);
        model.begin_txn();
        model.name_txn("id-primary demo");
        apply_op(&mut model, &serde_json::json!(
            { "op": "select_by_ids", "ids": ["eye"] }));
        apply_op(&mut model, &serde_json::json!(
            { "op": "copy_by_ids", "from": ["eye"], "dx": 50, "dy": 0 }));
        model.commit_txn();

        // capture_recipe is a PASS-THROUGH over the id-primary segment: it reads
        // the operand id from the op's `from` PARAM (no selection dependency —
        // select_by_ids' targets are NOT consulted).
        let segment = model.journal().last().expect("a committed transaction").ops.clone();
        // Guard: the captured segment is purely id-primary (proves the brittle
        // selection-relative bridge is NOT on this path).
        for op in &segment {
            assert!(matches!(op.op.as_str(), "select_by_ids" | "copy_by_ids"),
                "segment is id-primary, got {}", op.op);
        }
        let (recipe, inputs) = capture_recipe(&segment);
        assert_eq!(inputs, vec!["eye".to_string()]);
        assert_eq!(recipe.len(), 1);
        assert_eq!(recipe[0].op, "copy");
        assert_eq!(recipe[0].params["from"], serde_json::json!(["eye"]));

        // Wrap + re-derive against the EDITED source (eye moved to x=100 px).
        let mut common = CommonProps::default();
        common.id = Some("rec".into());
        let recorded = RecordedElem::new(
            recipe, inputs.into_iter().map(ElementRef).collect(), common);
        let edited_svg = setup_svg.replace(r#"x="0" y="0""#, r#"x="100" y="0""#);
        let edited_el = svg_to_document(&edited_svg)
            .get_element(&vec![0, 0]).expect("edited source").clone();
        struct OneResolver { id: String, el: Rc<crate::geometry::element::Element> }
        impl ElementResolver for OneResolver {
            fn resolve(&self, id: &ElementRef)
                -> Option<Rc<crate::geometry::element::Element>> {
                if id.0 == self.id { Some(self.el.clone()) } else { None }
            }
        }
        let resolver = OneResolver { id: "eye".into(), el: Rc::new(edited_el) };
        let mut visiting = std::collections::BTreeSet::new();
        let ps = recorded.evaluate_with(&resolver, &mut visiting).anchors();
        let actual = polygon_set_to_test_json(&ps);
        // The re-derived output tracks the edited source — the SAME golden the
        // selection-relative eye demo pins (the net offset is identical).
        let expected = read_fixture("production_capture/eye_demo_rederived.json");
        assert_eq!(actual, expected.trim(),
            "the id-primary recipe re-derived against the edited source, no \
             selection dependency");
    }

    #[test]
    fn operation_undo_redo_laws() {
        run_operation_fixture("operations/undo_redo_laws.json");
    }

    #[test]
    fn operation_controller_ops() {
        run_operation_fixture("operations/controller_ops.json");
    }

    /// Row 169: the opacity-mask ops by name (`doc.op`), each the Controller
    /// law: make (clip and invert from the op), release, and make leaving an
    /// existing mask untouched. Swift runs the same file.
    #[test]
    fn mask_ops_fixture() {
        run_operation_fixture("operations/mask_ops.json");
    }

    #[test]
    fn operation_tspan_ops() {
        run_operation_fixture("operations/tspan_ops.json");
    }

    #[test]
    fn operation_swap_paint() {
        // Row 786: each selected element exchanges its own two paints.
        run_operation_fixture("operations/swap_paint.json");
    }

    #[test]
    fn operation_swap_arrowheads() {
        // Row 802: each selected stroke exchanges its own two ends.
        run_operation_fixture("operations/swap_arrowheads.json");
    }

    #[test]
    fn operation_tspan_fill_ops() {
        run_operation_fixture("operations/tspan_fill_ops.json");
    }

    /// Symbols P2 operation fixtures (SYMBOLS.md §7): make_symbol, place_instance,
    /// detach, redefine. Each setup parses through the P1 SVG <defs> codec, runs
    /// the op, and pins the canonical JSON all four apps must reproduce.
    #[test]
    fn operation_symbols_ops() {
        run_operation_fixture("operations/symbols_ops.json");
    }

    /// Outline Stroke (STROKES.md): what each kind of element becomes.
    #[test]
    fn operation_outline_stroke_ops() {
        run_operation_fixture("operations/outline_stroke_ops.json");
    }

    /// Boolean grouping (OP_LOG.md §10 item 3): boolean_union + post-op simplify
    /// are one transaction with two child ops; the gate pins that the journal
    /// replays to the snapshot-path document.
    #[test]
    fn operation_boolean_ops() {
        run_operation_fixture("operations/boolean_ops.json");
    }

    /// `state.boolean_remove_redundant_points` defaults to FALSE
    /// (`workspace/state.yaml`), so the collinear-collapse pass does NOT
    /// run on a default boolean. The setup is two rects overlapping in x
    /// with the same y-extent, so the union's top and bottom edges each
    /// carry two vertices the sweep inserted at the operands' vertical
    /// edges — vertices the collapse pass would delete. The golden pins
    /// them present, which is what makes this fixture DISCRIMINATE the
    /// default instead of being blind to it (Swift defaulted the flag to
    /// true, so the pass ran in exactly one port). The same golden pins
    /// BOOLEAN.md's paint rule for UNION: the result carries the
    /// frontmost operand's fill and opacity (blue, 0.5), not the
    /// backmost's (red, 0.8) and not a reset 1.0.
    #[test]
    fn operation_boolean_collapse_default() {
        run_operation_fixture("operations/boolean_collapse_default.json");
    }

    /// PASTE AND LAYER STRUCTURE (LAYER_STRUCTURE.md R2/R3, ratified
    /// 2026-07-28). The family that did not exist: §5 records that `op_apply`
    /// had no `paste` verb in either port, so NO fixture could reach ANY paste
    /// behaviour and both rulings would have landed unwatched.
    ///
    /// It pins R2 and R3 over the SAME input rather than describing the
    /// difference: `paste_one_name_match_still_flattens_into_active` and
    /// `paste_preserving_one_name_match_appends_and_creates` paste one fragment
    /// (one layer name matching the document, one not) under each command. The
    /// first must land BOTH children in the active layer — that is R2 deleting
    /// Swift's name-matching from the default path — and the second must append
    /// into the matching layer and CREATE the missing one.
    ///
    /// The paste `svg` is VALUE-IN-OP, so the checkpoint_equivalence gate
    /// replays every case from the op's own params.
    #[test]
    fn operation_paste_layers() {
        run_operation_fixture("operations/paste_layers.json");
    }

    /// SELECT ALL SELECTS TOP-LEVEL OBJECTS (transcripts/LAYER_STRUCTURE.md §16,
    /// D2, RULED 2026-07-28) — and SELECTION ORDER IS PART OF THE DOCUMENT (§10,
    /// D6, ruled the same day).
    ///
    /// Neither could be watched before this family. `op_apply` had no
    /// `select_all` verb in either port, so nothing shared reached Select All;
    /// and the canonical-JSON selection serializer sorted by path in BOTH ports,
    /// so no golden anywhere could see the ORDER a selection was built in. The
    /// sort is gone and these goldens pin emission order, which is why the
    /// `copy_of_a_two_element_selection_emits_a_deterministic_order` case can
    /// require a NON-document order ([0,3] then [0,1]) and mean it.
    ///
    /// `a_marquee_and_select_all_agree_on_the_same_top_level_objects` shares
    /// `select_all_top_level_expected.json` with the Select All case, which is
    /// §16.4 (RULED 2026-07-29) made structural: the two operations must land on
    /// the SAME selection for this document, so if either drifts the shared
    /// golden reds.
    ///
    /// This comment previously said the marquee's group branch "is right for the
    /// marquee, which is the caller it was written for, and wrong only for
    /// Select All". That was the pre-§16.4 reading and it is no longer true. The
    /// branch pushed the group AND every unlocked member, and `copy_selection`
    /// reads that shape as a copy of the group PLUS a copy of each member into
    /// the source group — marquee-then-duplicate left the SOURCE holding four
    /// children instead of two.
    #[test]
    fn operation_select_all_top_level() {
        run_operation_fixture("operations/select_all_top_level.json");
    }

    /// PASTE AND A LOCKED TARGET — transcripts/LAYER_STRUCTURE.md §15 (RULED by
    /// JYH 2026-07-28): **refuse when the ARTIST chose the target, divert when
    /// the FRAGMENT chose it.** Plain Paste targets the ACTIVE layer, so a
    /// locked one refuses; preserving Paste targets a layer the fragment named,
    /// so a locked one diverts to `"Sky" → "Sky 2"`. Hidden is NOT locked and is
    /// appended into normally.
    ///
    /// It is the family `paste_layers.json` said it could not be: that file's
    /// own `_doc` records "WHAT THIS FAMILY CANNOT REACH: appending into a
    /// LOCKED or HIDDEN matching layer … no `setup_svg` can produce a locked
    /// layer". `jas:locked` (§13.1) retired that sentence.
    ///
    /// EVERY GOLDEN HERE IS IMPLEMENTATION-INDEPENDENT, which is what let the
    /// family go red in both ports at once. A refusal points at its own family's
    /// SETUP golden by file identity; a divert points at a CONTROL case that
    /// pastes a fragment layer literally named `"Sky 2"`, which this ruling does
    /// not touch — so the divert is pinned as an EQUATION rather than as a
    /// snapshot of the code that implements it.
    #[test]
    fn operation_paste_locked_layers() {
        run_operation_fixture("operations/paste_locked_layers.json");
    }

    /// WHAT THE CLIPBOARD HOLDS DECIDES WHAT PASTE DOES — D4/D5, ratified
    /// 2026-07-28 (Swift is canon; Rust drops its internal-clipboard fallback).
    ///
    /// `paste_layers.json` carries the fragment MARKUP in `svg`, which
    /// presupposes the SVG branch was already chosen. This family carries the
    /// RAW CLIPBOARD PAYLOAD in `text` — before any branch is chosen — so it is
    /// the only thing that can watch the DISPATCH: text becomes a Text element,
    /// an empty or unreadable clipboard is a no-op, and an SVG payload still
    /// reaches the shared paste body.
    ///
    /// It is NOT a parallel path.
    /// `paste_clipboard_svg_payload_through_text_equals_the_svg_param` points at
    /// `paste_layers.json`'s OWN golden file, so a second copy of the paste body
    /// behind the `text` param could not stay agreeing with it.
    #[test]
    fn operation_paste_clipboard_text() {
        run_operation_fixture("operations/paste_clipboard_text.json");
    }

    /// A LIVE COPY IS PASTED WITH ITS ORIGINAL, AND NO PASTE GIVES TWO THINGS
    /// ONE ID (SYMBOLS.md §7, Copy and paste). Every golden is a hand-written
    /// document, none taken from a port.
    #[test]
    fn operation_paste_live_copies() {
        run_operation_fixture("operations/paste_live_copies.json");
    }

    /// REPEATED PASTES STACK WITH CUMULATIVE OFFSETS — `workspace/actions.yaml`
    /// §paste, a sentence the spec has carried since it was written and which
    /// NEITHER active port implemented: the second paste landed exactly on the
    /// first. Both ports were wrong together, so the written requirement
    /// governs (JYH, 2026-07-28: "follow the spec").
    ///
    /// The family pins the three run positions (36 / 60 / 84 in document space)
    /// and the four decisions the sentence leaves open — reset keyed to the
    /// PAYLOAD, `paste_in_place` outside the run, preserving-layers sharing the
    /// one run, and a paste that lands nothing not advancing it. Two of its
    /// vectors point at ANOTHER vector's golden by file identity rather than
    /// carrying a second copy.
    ///
    /// `paste_clipboard_text_payload_stacks_too` is the one that matters most:
    /// `text` is the raw clipboard payload, which is what production reads in
    /// both ports, so a run implemented on the corpus-only `svg` param alone
    /// would still leave the artist pasting on one spot.
    ///
    /// UNDO is NOT reachable from here (the runner applies `history` after every
    /// transaction) and is pinned by `op_apply::paste_stacking_tests` and its
    /// Swift twin instead.
    #[test]
    fn operation_paste_stacking() {
        run_operation_fixture("operations/paste_stacking.json");
    }

    /// LOCK IS INHERITED, NOT MATERIALIZED — transcripts/LAYER_STRUCTURE.md §13
    /// (RULED by JYH 2026-07-28). A locked layer locks everything inside it, at
    /// every depth, and those elements cannot be individually unlocked.
    ///
    /// Drives the two selection seams the ruling names: `select_element` (the
    /// path-addressed click, where the element's OWN `locked` was read one line
    /// above an INHERITED `effective_visibility`) and `select_rect` (the
    /// marquee). Both op verbs route through the production `Controller`
    /// mutators.
    ///
    /// This family could not have existed before `jas:locked` landed the same
    /// day (§13.1): every case is seeded from a `setup_svg`, and until then the
    /// SVG codec dropped `common.locked` in both ports, so NO shared fixture
    /// anywhere could start from a locked document.
    #[test]
    fn operation_lock_inheritance() {
        run_operation_fixture("operations/lock_inheritance.json");
    }

    /// G11 step 4: `select_rect` with `root` walks the isolation root's
    /// children; without `root` it is the layer walk. Goldens from the reference.
    #[test]
    fn operation_isolation_marquee() {
        run_operation_fixture("operations/isolation_marquee.json");
    }

    /// MATERIALIZATION IS REPEALED — transcripts/LAYER_STRUCTURE.md §13.
    ///
    /// The shipped spec (`workspace/panels/layers.yaml`, `workspace/actions.yaml`
    /// §toggle_element_lock) said locking a container WRITES `locked = true`
    /// onto each direct child and restores saved states on unlock, while the
    /// Rust comments in `controller.rs` / `doc_primitives.rs` asserted the
    /// opposite. Nothing could see the contradiction because the lock button's
    /// document work lived only behind a Dioxus click handler — no op verb, no
    /// action, no gesture reached it.
    ///
    /// The `toggle_element_lock` verb this family added routes through the SAME
    /// pure `Document::toggling_element_lock` the panel calls, so it gates the panel's
    /// behaviour rather than duplicating it.
    #[test]
    fn operation_lock_toggle_no_materialization() {
        run_operation_fixture("operations/lock_toggle_no_materialization.json");
    }

    /// §16.4: a selection never holds an element and its own descendant, whoever
    /// wrote it, and a duplicate of it is one copy; and a layer in a layer
    /// answers as a group does.
    #[test]
    fn operation_outermost_selection() {
        run_operation_fixture("operations/outermost_selection.json");
        run_operation_fixture("operations/layer_in_a_layer.json");
    }

    /// The Layers panel's drop, one operation (row 310).
    #[test]
    fn operation_move_elements() {
        run_operation_fixture("operations/move_elements.json");
    }

    /// Row 810: marquee selection over TransformedElem elements.
    #[test]
    fn operation_marquee_transformed() {
        run_operation_fixture("operations/marquee_transformed.json");
    }

    /// Row 856: marquee selection skips hidden/locked shapes and group members inside TransformedElem.
    #[test]
    fn operation_marquee_transformed_hidden_locked() {
        run_operation_fixture("operations/marquee_transformed_hidden_locked.json");
    }

    /// STATUS-jas item 38 step 2: the Layers row's eye and rename ops, through
    /// `Document::cycling_element_visibility` / `naming_element`.
    #[test]
    fn operation_layers_row_ops() {
        run_operation_fixture("operations/layers_row_ops.json");
        run_operation_fixture("operations/select_path.json");
        run_operation_fixture("operations/set_target_layer.json");
    }

    /// `Object > Lock` STOPPED MATERIALIZING — transcripts/LAYER_STRUCTURE.md
    /// §13. The sibling of the family above, and the half of the repeal that
    /// was left behind: §13 repaired the Layers-panel path
    /// (`Document::toggling_element_lock`) and `lock_selection` kept a SECOND,
    /// recursive implementation that stamped `locked = true` onto every
    /// descendant of a Group.
    ///
    /// Worse than a leftover once §13.1 landed `jas:locked`: the stamped flags
    /// survive save and reload, and under inheritance nothing in the UI can
    /// clear one of them — the artist opens the parent and the children stay
    /// locked.
    ///
    /// Two of the goldens are the PANEL family's own, by file identity, so the
    /// gate states the two paths are one behaviour rather than describing the
    /// answer twice.
    #[test]
    fn operation_lock_selection_no_materialization() {
        run_operation_fixture("operations/lock_selection_no_materialization.json");
    }

    /// Print-config field setters (OP_LOG.md §9 Phase P1): the eight doc.*
    /// print-config verbs journal real ops through `op_apply`. The fixtures span
    /// all four target structs (document_setup, print_preferences root,
    /// output.inks[index], graphics/color_management/marks/output/advanced) plus
    /// a type-mismatch skip case. The checkpoint_equivalence gate (run by
    /// `assert_operation_test`) proves each journaled op replays byte-identically
    /// to the snapshot-path document — i.e. the arm both mutates and replays.
    #[test]
    fn operation_print_config_setters() {
        run_operation_fixture("operations/print_config_setters.json");
    }

    /// Artboard doc.* setters (OP_LOG.md §9 Phase P2): the five no-id-minting
    /// artboard verbs journal real ops through `op_apply`. `set_artboard_field`
    /// targets one artboard by id and applies one field per op — the batch
    /// fixture proves the ten field-call action (artboard_options_confirm) lands
    /// as TEN distinct ops inside ONE transaction (one-op-per-field-call
    /// granularity) plus the two document-global `set_artboard_options_field`
    /// ops. A type-mismatch / missing-id case proves the skip records nothing.
    /// The checkpoint_equivalence gate (run by `assert_operation_test`) proves
    /// each journaled op replays byte-identically to the snapshot-path document.
    #[test]
    fn operation_artboard_set_field_batch() {
        run_operation_fixture("operations/artboard_set_field_batch.json");
    }

    /// Artboard reorder (OP_LOG.md §9 Phase P2): `move_artboards_up` /
    /// `move_artboards_down` swap each selected artboard with its unselected
    /// neighbor. Includes a no-op-at-the-boundary case (a top artboard moved up
    /// journals nothing). targets carry the moved ids.
    #[test]
    fn operation_artboard_reorder() {
        run_operation_fixture("operations/artboard_reorder.json");
    }

    /// The dialog Rearrange All Artboards (ARTBOARDS_PRINT.md).
    #[test]
    fn operation_artboard_rearrange() {
        run_operation_fixture("operations/artboard_rearrange.json");
    }

    /// Artboard delete (OP_LOG.md §9 Phase P2): `delete_artboard_by_id` retains
    /// the artboards whose id differs from the target; a missing-id delete
    /// journals nothing (no effective change). targets carry the deleted id.
    #[test]
    fn operation_artboard_delete() {
        run_operation_fixture("operations/artboard_delete.json");
    }

    /// Artboard create (OP_LOG.md §9 Phase P3): `create_artboard` is the FIRST
    /// id-minting verb to journal through `op_apply`. Under the VALUE-IN-OP id
    /// strategy the op carries the minted `id` as a LITERAL (the harness fixtures
    /// supply FIXED ids — `abZZ`/`abYY`/`abXX`) and a RESOLVED `fields` object;
    /// the op_apply arm reads them VERBATIM and NEVER mints / NEVER taps entropy /
    /// NEVER runs the collision-retry. The checkpoint_equivalence gate (run by
    /// `assert_operation_test`) proves the journaled op replays byte-identically
    /// to the snapshot-path document — INCLUDING the new artboard with its literal
    /// id. A type-mismatch field is skipped (the artboard keeps the default for
    /// that field) while the create itself still lands.
    #[test]
    fn operation_artboard_create() {
        run_operation_fixture("operations/artboard_create.json");
    }

    /// Artboard duplicate (OP_LOG.md §9 Phase P3): `duplicate_artboard` clones a
    /// source artboard (by `id`) and writes the minted `new_id` + the RESOLVED
    /// `name` + `offset_x`/`offset_y` as LITERALS. The op_apply arm reads them
    /// VERBATIM and NEVER mints (no entropy / no collision-retry on replay) and
    /// NEVER re-derives the name. A missing source id is a no-op that journals
    /// nothing. The checkpoint_equivalence gate proves byte-identical replay.
    #[test]
    fn operation_artboard_duplicate() {
        run_operation_fixture("operations/artboard_duplicate.json");
    }

    /// Structural tree-mutation verbs (OP_LOG.md §9 Phase P4): `delete_at`
    /// removes the element at a path (a missing path is a no-op that journals
    /// nothing); `insert_after` / `insert_at` carry the WHOLE element to insert as
    /// LITERAL serde JSON in the op (VALUE-IN-OP, §7) and insert it VERBATIM —
    /// the carried id (`dup-1` / `ins-1` / `lyr-1`) survives byte-identically on
    /// replay; `delete_selection` operates on the serialized selection. A
    /// malformed/absent element or path SKIPS (records nothing) without panicking.
    /// The checkpoint_equivalence gate (run by `assert_operation_test`) proves each
    /// journaled op replays byte-identically to the snapshot-path document —
    /// INCLUDING the inserted element with its literal id — which is the heart of
    /// the element value-in-op strategy.
    #[test]
    fn operation_structural_delete_at() {
        run_operation_fixture("operations/structural_delete_at.json");
    }

    #[test]
    fn operation_structural_delete_selection() {
        run_operation_fixture("operations/structural_delete_selection.json");
    }

    #[test]
    fn operation_structural_insert_after() {
        run_operation_fixture("operations/structural_insert_after.json");
    }

    #[test]
    fn operation_structural_insert_at() {
        run_operation_fixture("operations/structural_insert_at.json");
    }

    /// EDIT_SEMANTICS_FREEZE.md T4 (the BYSTANDER CLAUSE) as a cross-port byte
    /// gate: *an edit preserves, unchanged, every element it does not name —
    /// including the containers it rebuilds to reach its target.* The three
    /// structural mutators (replace / delete / insert-after) each reach a
    /// grandchild through a Layer and a Group that both carry an `id`, a `name`
    /// and — for the replace vector — a non-default `visibility`. Everything the
    /// shared test-JSON encoding can see about those two containers must survive
    /// the edit byte-identically. Rust conformed on the day this landed; the
    /// fixture exists because the Swift twin did not (its private `withChildren`
    /// rebuilt Layer/Group from four fields), and a per-port unit test cannot
    /// discharge the ratification condition on its own.
    #[test]
    fn operation_bystander_containers() {
        run_operation_fixture("operations/bystander_containers.json");
    }

    #[test]
    fn operation_selection_after_structural_edits() {
        run_operation_fixture("operations/selection_after_structural_edits.json");
    }

    #[test]
    fn operation_focus_paths_after_structural_edits() {
        use crate::document::controller::Controller;
        use crate::document::document::{Document, ElementSelection};
        use crate::document::model::{EditingTarget, Model};
        use crate::document::op_apply::op_apply as apply_op;
        use crate::geometry::element::{CommonProps, Element, GroupElem, LayerElem, Mask, RectElem};
        use crate::tools::tool::{CanvasTool, KeyMods};
        use crate::tools::type_tool::TypeTool;
        use std::rc::Rc;

        fn find_by_id<'a>(doc: &'a Document, id: &str) -> Option<&'a Element> {
            fn walk<'a>(el: &'a Element, id: &str) -> Option<&'a Element> {
                if el.common().id.as_deref() == Some(id) {
                    return Some(el);
                }
                if let Element::Live(crate::geometry::live::LiveVariant::Transformed(t)) = el {
                    return walk(&t.child, id);
                }
                if let Some(children) = el.children() {
                    for c in children {
                        if let Some(hit) = walk(c, id) {
                            return Some(hit);
                        }
                    }
                }
                None
            }
            for layer in &doc.layers {
                if let Some(hit) = walk(layer, id) {
                    return Some(hit);
                }
            }
            None
        }

        fn mask_child_ids(el: Option<&Element>) -> Vec<String> {
            let Some(mut el) = el else { return Vec::new() };
            while let Element::Live(crate::geometry::live::LiveVariant::Transformed(t)) = el {
                if el.common().mask.is_some() {
                    break;
                }
                el = &t.child;
            }
            let Some(m) = el.common().mask.as_ref() else { return Vec::new() };
            m.subtree
                .children()
                .map(|cs| cs.iter().filter_map(|c| c.common().id.clone()).collect())
                .unwrap_or_default()
        }

        fn build_mask(item: &serde_json::Value, id: &str) -> Option<Box<crate::geometry::element::Mask>> {
            use crate::geometry::element::{CommonProps, Element, GroupElem, Mask, RectElem};
            if !item["masked"].as_bool().unwrap_or(false) {
                return None;
            }
            let mc = Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 5.0, height: 5.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps { id: Some(format!("m_{id}")), ..Default::default() },
            });
            Some(Box::new(Mask {
                subtree: Box::new(Element::Group(GroupElem {
                    children: vec![Rc::new(mc)],
                    common: CommonProps::default(),
                    isolated_blending: false,
                    knockout_group: false,
                })),
                clip: true,
                invert: false,
                disabled: false,
                linked: true,
                unlink_transform: None,
            }))
        }

        fn build_item(item: &serde_json::Value) -> Rc<Element> {
            use crate::geometry::element::{BlendMode, CommonProps, Element, GroupElem, RectElem, Transform};
            use crate::geometry::live::{ElementRef, LiveVariant, ReferenceElem, TransformedElem};
            let id = item["id"].as_str().unwrap().to_string();
            let opacity = item["opacity"].as_f64().unwrap_or(1.0);
            let mode = match item["mode"].as_str() {
                Some("multiply") => BlendMode::Multiply,
                _ => BlendMode::Normal,
            };
            match item["type"].as_str().unwrap() {
                "rect" => {
                    let mask = build_mask(item, &id);
                    Rc::new(Element::Rect(RectElem {
                        x: item["x"].as_f64().unwrap(),
                        y: 0.0,
                        width: 10.0,
                        height: 10.0,
                        rx: 0.0,
                        ry: 0.0,
                        fill: None,
                        stroke: None,
                        fill_gradient: None,
                        stroke_gradient: None,
                        common: CommonProps { id: Some(id), mask, opacity, mode, ..Default::default() },
                    }))
                }
                "text" => {
                    let x = item["x"].as_f64().unwrap();
                    let y = item["y"].as_f64().unwrap();
                    let content = item["content"].as_str().unwrap();
                    let tdoc = crate::geometry::svg::svg_to_document(&format!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg"><text id="{id}" x="{x}" y="{y}" font-size="12">{content}</text></svg>"#
                    ));
                    tdoc.layers[0].children().unwrap()[0].clone()
                }
                "group" => {
                    let mask = build_mask(item, &id);
                    let gchildren: Vec<Rc<Element>> = item["children"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(build_item)
                        .collect();
                    Rc::new(Element::Group(GroupElem {
                        children: gchildren,
                        common: CommonProps { id: Some(id), mask, opacity, mode, ..Default::default() },
                        isolated_blending: false,
                        knockout_group: false,
                    }))
                }
                "reference" => {
                    let mask = build_mask(item, &id);
                    let target = item["target"].as_str().unwrap().to_string();
                    Rc::new(Element::Live(LiveVariant::Reference(ReferenceElem::new(
                        ElementRef(target),
                        CommonProps { id: Some(id), mask, opacity, mode, ..Default::default() },
                    ))))
                }
                "transformed" => {
                    let mask = build_mask(item, &id);
                    let child = build_item(&item["child"]);
                    let scale_strokes = item["scale_strokes"].as_bool().unwrap_or(true);
                    Rc::new(Element::Live(LiveVariant::Transformed(TransformedElem {
                        child,
                        matrix: Transform::scale(2.0, 2.0),
                        scale_strokes,
                        common: CommonProps { id: Some(id), mask, opacity, mode, ..Default::default() },
                    })))
                }
                other => panic!("unknown item type {other}"),
            }
        }

        let raw = read_fixture("operations/focus_paths_after_structural_edits.json");
        let data: serde_json::Value = serde_json::from_str(&raw).unwrap();
        for case in data["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let children: Vec<Rc<Element>> = case["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(build_item)
                .collect();
            let sel: Vec<ElementSelection> = case["initial_selection"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| ElementSelection::all(p.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect()))
                .collect();
            let doc = Document {
                layers: vec![Element::Layer(LayerElem {
                    children,
                    common: CommonProps { name: Some("L1".into()), ..Default::default() },
                    isolated_blending: false,
                    knockout_group: false,
                    color: None, prints: true,
                })],
                selected_layer: 0,
                selection: sel,
                ..Document::default()
            };
            let mut model = Model::new(doc, None);
            let mut tool = TypeTool::new();

            let init = &case["initial_focus"];
            if let Some(mp) = init.get("editing_target_mask").and_then(|v| v.as_array()) {
                model.editing_target = EditingTarget::Mask(mp.iter().map(|v| v.as_u64().unwrap() as usize).collect());
            }
            if let Some(ip) = init.get("mask_isolation").and_then(|v| v.as_array()) {
                model.mask_isolation_path = Some(ip.iter().map(|v| v.as_u64().unwrap() as usize).collect());
            }
            if let Some(kp) = init.get("align_key").and_then(|v| v.as_array()) {
                let p: Vec<usize> = kp.iter().map(|v| v.as_u64().unwrap() as usize).collect();
                model.set_key_watch(Some(crate::document::model::KeyWatch { path: p, dropped: false }));
            }
            if let Some(tp) = init.get("typing_path").and_then(|v| v.as_array()) {
                let path: Vec<usize> = tp.iter().map(|v| v.as_u64().unwrap() as usize).collect();
                let (tx, ty) = match model.document().get_element(&path).unwrap() {
                    Element::Text(t) => (t.x + 2.0, t.y + 4.0),
                    other => panic!("{name}: expected Text at {path:?}, got {other:?}"),
                };
                tool.on_press(&mut model, tx, ty, false, false);
                tool.on_release(&mut model, tx, ty, false, false);
                for _ in 0..10 {
                    tool.on_key_event(&mut model, "ArrowRight", KeyMods::default());
                }
                assert!(tool.is_editing(), "{name}: failed to open initial typing session");
            }

            for step in case["steps"].as_array().unwrap() {
                if step.get("op").is_some() {
                    model.begin_txn();
                    apply_op(&mut model, step).unwrap_or_else(|e| panic!("{name}: apply_op failed: {e:?}"));
                    model.commit_txn();
                } else if step.get("undo").and_then(|v| v.as_bool()).unwrap_or(false) {
                    model.undo();
                } else if step.get("redo").and_then(|v| v.as_bool()).unwrap_or(false) {
                    model.redo();
                } else if step.get("release_transform").and_then(|v| v.as_bool()).unwrap_or(false) {
                    Controller::release_transform(&mut model);
                } else if let Some(st) = step.get("add_stroke") {
                    let sid = st["id"].as_str().unwrap().to_string();
                    Controller::add_element(
                        &mut model,
                        Element::Rect(RectElem {
                            x: 1.0, y: 1.0, width: 3.0, height: 3.0, rx: 0.0, ry: 0.0,
                            fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                            common: CommonProps { id: Some(sid), ..Default::default() },
                        }),
                    );
                } else if let Some(k) = step.get("type_key").and_then(|v| v.as_str()) {
                    tool.on_key_event(&mut model, k, KeyMods::default());
                }
            }

            let exp = &case["expect"];
            if let Some(want_v) = exp.get("editing_target_mask") {
                let want: Option<Vec<usize>> = want_v.as_array().map(|a| a.iter().map(|v| v.as_u64().unwrap() as usize).collect());
                let got = match &model.editing_target {
                    EditingTarget::Mask(p) => Some(p.clone()),
                    EditingTarget::Content => None,
                };
                assert_eq!(got, want, "{name}: editing_target_mask");
            }
            if let Some(want_v) = exp.get("mask_isolation") {
                let want: Option<Vec<usize>> = want_v.as_array().map(|a| a.iter().map(|v| v.as_u64().unwrap() as usize).collect());
                assert_eq!(model.mask_isolation_path, want, "{name}: mask_isolation");
            }
            if let Some(want_v) = exp.get("typing_path") {
                let want: Option<Vec<usize>> = want_v.as_array().map(|a| a.iter().map(|v| v.as_u64().unwrap() as usize).collect());
                let got = tool.session().map(|s| s.current_path());
                assert_eq!(got, want, "{name}: typing_path");
            }
            if let Some(want_v) = exp.get("align_key") {
                let want: Option<Vec<usize>> = want_v.as_array().map(|a| a.iter().map(|v| v.as_u64().unwrap() as usize).collect());
                let got = model.key_watch().filter(|w| !w.dropped).map(|w| w.path.clone());
                assert_eq!(got, want, "{name}: align_key");
            }
            if let Some(mid_v) = exp.get("stroke_in_mask_of_id") {
                if let Some(mid) = mid_v.as_str() {
                    let ids = mask_child_ids(find_by_id(model.document(), mid));
                    assert!(ids.iter().any(|x| x == "new_stroke"), "{name}: stroke missing from mask of {mid}, got {ids:?}");
                }
                if let Some(li) = exp.get("stroke_in_layer_index").and_then(|v| v.as_u64()) {
                    let lids: Vec<String> = model.document().layers[li as usize]
                        .children()
                        .unwrap()
                        .iter()
                        .filter_map(|c| c.common().id.clone())
                        .collect();
                    assert!(lids.iter().any(|x| x == "new_stroke"), "{name}: stroke missing from layer {li}, got {lids:?}");
                }
            }
            if let Some(uid) = exp.get("untouched_mask_of_id").and_then(|v| v.as_str()) {
                let ids = mask_child_ids(find_by_id(model.document(), uid));
                assert!(!ids.iter().any(|x| x == "new_stroke"), "{name}: stroke wrongly landed in mask of {uid}: {ids:?}");
            }
            if let Some(map) = exp.get("text_by_id").and_then(|v| v.as_object()) {
                for (tid, want_t) in map {
                    let el = find_by_id(model.document(), tid).unwrap_or_else(|| panic!("{name}: missing text {tid}"));
                    let Element::Text(t) = el else { panic!("{name}: {tid} not Text") };
                    assert_eq!(t.content(), want_t.as_str().unwrap(), "{name}: text {tid} content");
                }
            }
        }
    }

    /// Row 902: Path Eraser, Blob Brush paint/erase, and Delete Anchor on a
    /// path that disappears build a `PathRemap`, remap selection and layer
    /// (Path Eraser clears selection), go through `edit_document_with_remap`
    /// so open masks/focus track shifted siblings, and restore them on Undo.
    #[test]
    fn operation_tool_effects_focus_and_selection_remap() {
        use crate::document::document::{Document, ElementSelection};
        use crate::document::model::{EditingTarget, Model};
        use crate::geometry::element::{
            Color, CommonProps, Element, Fill, FillRule, GroupElem, LayerElem, Mask,
            PathCommand, PathElem, RectElem, Stroke,
        };
        use crate::interpreter::effects::run_effects;
        use crate::interpreter::point_buffers;
        use crate::interpreter::state_store::StateStore;
        use std::rc::Rc;

        fn build_mask(item: &serde_json::Value, id: &str) -> Option<Box<Mask>> {
            if !item["masked"].as_bool().unwrap_or(false) {
                return None;
            }
            let mc = Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 5.0, height: 5.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps { id: Some(format!("m_{id}")), ..Default::default() },
            });
            // A mask that is no container takes no drawing: a blob then goes
            // into the layer though the mask is edited.
            let subtree = if item["mask_is_a_shape"].as_bool().unwrap_or(false) {
                mc
            } else {
                Element::Group(GroupElem {
                    children: vec![Rc::new(mc)],
                    common: CommonProps::default(),
                    isolated_blending: false,
                    knockout_group: false,
                })
            };
            Some(Box::new(Mask {
                subtree: Box::new(subtree),
                clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
            }))
        }

        fn build_item(item: &serde_json::Value) -> Rc<Element> {
            let id = item["id"].as_str().unwrap().to_string();
            let mask = build_mask(item, &id);
            match item["type"].as_str().unwrap() {
                "rect" => Rc::new(Element::Rect(RectElem {
                    x: item["x"].as_f64().unwrap(),
                    y: item.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                    fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                    common: CommonProps { id: Some(id), mask, ..Default::default() },
                })),
                "path" => {
                    let cmds: Vec<PathCommand> = item["d"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|c| match c["cmd"].as_str().unwrap() {
                            "M" => PathCommand::MoveTo {
                                x: c["x"].as_f64().unwrap(),
                                y: c["y"].as_f64().unwrap(),
                            },
                            "L" => PathCommand::LineTo {
                                x: c["x"].as_f64().unwrap(),
                                y: c["y"].as_f64().unwrap(),
                            },
                            "Z" => PathCommand::ClosePath,
                            other => panic!("unexpected path cmd {other}"),
                        })
                        .collect();
                    let fill = item
                        .get("fill")
                        .and_then(|v| v.as_str())
                        .map(|hex| Fill::new(Color::from_hex(hex).unwrap()));
                    let stroke = if fill.is_some() {
                        None
                    } else {
                        Some(Stroke::new(Color::from_hex("#000000").unwrap(), 1.0))
                    };
                    let tool_origin = item
                        .get("tool_origin")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    Rc::new(Element::Path(PathElem {
                        d: cmds,
                        fill,
                        stroke,
                        width_points: Vec::new(),
                        common: CommonProps {
                            id: Some(id),
                            mask,
                            tool_origin,
                            ..Default::default()
                        },
                        fill_gradient: None,
                        stroke_gradient: None,
                        stroke_brush: None,
                        stroke_brush_overrides: None,
                        fill_rule: FillRule::NonZero,
                    }))
                }
                other => panic!("unknown item type {other}"),
            }
        }

        fn check_expect(model: &Model, exp: &serde_json::Value, label: &str) {
            if let Some(want_arr) = exp.get("selection").and_then(|v| v.as_array()) {
                let mut got: Vec<Vec<usize>> = model
                    .document()
                    .selection
                    .iter()
                    .map(|es| es.path.clone())
                    .collect();
                got.sort();
                let mut want: Vec<Vec<usize>> = want_arr
                    .iter()
                    .map(|p| {
                        p.as_array()
                            .unwrap()
                            .iter()
                            .map(|v| v.as_u64().unwrap() as usize)
                            .collect()
                    })
                    .collect();
                want.sort();
                assert_eq!(got, want, "{label}: selection");
            }
            if let Some(want_v) = exp.get("editing_target_mask") {
                let want: Option<Vec<usize>> = want_v.as_array().map(|a| {
                    a.iter().map(|v| v.as_u64().unwrap() as usize).collect()
                });
                let got = match &model.editing_target {
                    EditingTarget::Mask(p) => Some(p.clone()),
                    EditingTarget::Content => None,
                };
                assert_eq!(got, want, "{label}: editing_target_mask");
            }
            if let Some(want_v) = exp.get("mask_isolation") {
                let want: Option<Vec<usize>> = want_v.as_array().map(|a| {
                    a.iter().map(|v| v.as_u64().unwrap() as usize).collect()
                });
                assert_eq!(model.mask_isolation_path, want, "{label}: mask_isolation");
            }
            if let Some(want_id) = exp.get("mask_target_id").and_then(|v| v.as_str()) {
                let mp = match &model.editing_target {
                    EditingTarget::Mask(p) => p,
                    EditingTarget::Content => panic!("{label}: expected open mask target"),
                };
                let el = model
                    .document()
                    .get_element(mp)
                    .unwrap_or_else(|| panic!("{label}: mask path {mp:?} missing"));
                assert_eq!(el.common().id.as_deref(), Some(want_id), "{label}: mask_target_id");
            }
        }

        let raw = read_fixture("operations/tool_effects_focus_and_selection_remap.json");
        let data: serde_json::Value = serde_json::from_str(&raw).unwrap();
        for case in data["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let children: Vec<Rc<Element>> = case["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(build_item)
                .collect();
            let sel: Vec<ElementSelection> = case["initial_selection"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    ElementSelection::all(
                        p.as_array()
                            .unwrap()
                            .iter()
                            .map(|v| v.as_u64().unwrap() as usize)
                            .collect(),
                    )
                })
                .collect();
            let doc = Document {
                layers: vec![Element::Layer(LayerElem {
                    children,
                    common: CommonProps { name: Some("L1".into()), ..Default::default() },
                    isolated_blending: false,
                    knockout_group: false,
                    color: None, prints: true,
                })],
                selected_layer: 0,
                selection: sel,
                ..Document::default()
            };
            let mut model = Model::new(doc, None);
            let init = &case["initial_focus"];
            if let Some(mp) = init.get("editing_target_mask").and_then(|v| v.as_array()) {
                model.editing_target = EditingTarget::Mask(
                    mp.iter().map(|v| v.as_u64().unwrap() as usize).collect(),
                );
            }
            if let Some(ip) = init.get("mask_isolation").and_then(|v| v.as_array()) {
                model.mask_isolation_path =
                    Some(ip.iter().map(|v| v.as_u64().unwrap() as usize).collect());
            }

            let mut store = StateStore::new();
            store.set("fill_color", serde_json::json!("#ff0000"));
            store.set("blob_brush_size", serde_json::json!(10.0));
            store.set("blob_brush_angle", serde_json::json!(0.0));
            store.set("blob_brush_roundness", serde_json::json!(100.0));
            if let Some(buf) = case.get("buffer") {
                let bname = buf["name"].as_str().unwrap();
                point_buffers::clear(bname);
                for pt in buf["points"].as_array().unwrap() {
                    let arr = pt.as_array().unwrap();
                    point_buffers::push(bname, arr[0].as_f64().unwrap(), arr[1].as_f64().unwrap());
                }
            }

            let effects = vec![case["effect"].clone()];
            run_effects(&effects, &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);

            check_expect(&model, &case["expect_after"], &format!("{name} [after]"));
            model.undo();
            check_expect(&model, &case["expect_after_undo"], &format!("{name} [after undo]"));
        }
    }

    /// OP_LOG.md §9 Phase P4 — Fork-4 targets: an inserting verb whose carried
    /// element has a `common.id` records that id in `targets`. The byte-gate
    /// ignores targets, so this is the only place it is pinned.
    #[test]
    fn operation_structural_insert_records_id_targets() {
        // insert_after carries id "dup-1"; insert_at carries "ins-1" (nested) and
        // "lyr-1" (top-level layer).
        let cases: &[(&str, &str, &str)] = &[
            ("operations/structural_insert_after.json", "structural_insert_after_child", "dup-1"),
            ("operations/structural_insert_at.json", "structural_insert_at_nested", "ins-1"),
            ("operations/structural_insert_at.json", "structural_insert_at_top_level_layer", "lyr-1"),
        ];
        for (fixture, name, expected_id) in cases {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            let tc = tests.as_array().unwrap().iter()
                .find(|t| t["name"].as_str() == Some(name))
                .unwrap_or_else(|| panic!("fixture case {name} not found"));
            let model = run_operation_model(tc);
            let last = model.journal().last().expect("a committed transaction");
            assert_eq!(last.ops.len(), 1, "{name}: one insert op journaled");
            assert_eq!(last.ops[0].targets, vec![expected_id.to_string()],
                "{name}: targets carry the inserted element's literal id (value-in-op)");
        }
    }

    /// OP_LOG.md §9 Phase P4 — element value-in-op replay determinism: the SAME
    /// journal (carrying the WHOLE element JSON) replays to the SAME document
    /// TWICE, and the inserted element keeps its literal id (no re-mint, no
    /// entropy). Covers the two inserting verbs.
    #[test]
    fn operation_structural_insert_replay_is_deterministic() {
        for fixture in &[
            "operations/structural_insert_after.json",
            "operations/structural_insert_at.json",
        ] {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            for tc in tests.as_array().unwrap() {
                let model = run_operation_model(tc);
                let setup = tc["setup_svg"].as_str().unwrap();
                let head = model.journal_head();
                let replay1 = replay_journal(setup, model.journal(), head);
                let replay2 = replay_journal(setup, model.journal(), head);
                assert_eq!(
                    replay1, replay2,
                    "replay of '{}' is non-deterministic (value-in-op element must \
                     insert byte-identically with its literal id)",
                    tc["name"].as_str().unwrap()
                );
            }
        }
    }

    /// CONCEPTS.md §7 — the concept-pack ops journal + replay byte-identically.
    /// `place_concept_instance` appends a value-in-op `Generated` element (concept
    /// id + resolved default params + minted id); `set_concept_param` tunes one
    /// param of the `Generated` at `path`. Every operand is value-in-op, so the
    /// journal replays to the SAME document the live edit produced (the
    /// checkpoint_equivalence gate, OP_LOG.md §6) — even though the registry the
    /// defaults came from is never consulted on replay.
    #[test]
    fn operation_concept_ops_replay_is_deterministic() {
        let setup = "rect_basic.svg";
        let setup_svg = read_fixture(&format!("svg/{}", setup));
        let mut model = Model::new(svg_to_document(&setup_svg), None);

        // Place a hexagon instance with a literal id + resolved default params.
        model.begin_txn();
        model.name_txn("place_concept_instance");
        apply_op(
            &mut model,
            &serde_json::json!({
                "op": "place_concept_instance",
                "concept_id": "regular_polygon",
                "params": { "sides": 6.0, "radius": 50.0 },
                "elem_id": "concept-1",
            }),
        );
        model.commit_txn();

        // Tune one param (sides 6 -> 8). The Generated sits at [0,1], after the
        // rect that rect_basic.svg seeds the single layer with.
        model.begin_txn();
        model.name_txn("set_concept_param");
        apply_op(
            &mut model,
            &serde_json::json!({
                "op": "set_concept_param",
                "path": [0, 1],
                "name": "sides",
                "value": 8.0,
            }),
        );
        model.commit_txn();

        let live = <DocumentOps as OpWorld>::to_test_json(&model);
        assert!(
            live.contains("\"concept\":\"regular_polygon\""),
            "the placed Generated instance is in the document: {live}"
        );
        assert!(
            live.contains("\"concept-1\""),
            "the value-in-op id survives into the document: {live}"
        );
        assert!(
            live.contains("\"sides\":8"),
            "set_concept_param tuned sides to 8: {live}"
        );

        // checkpoint_equivalence: the journal replays to the SAME document, twice.
        let head = model.journal_head();
        let replay1 = replay_journal(setup, model.journal(), head);
        let replay2 = replay_journal(setup, model.journal(), head);
        assert_eq!(
            replay1, replay2,
            "concept-op replay is non-deterministic"
        );
        assert_eq!(
            replay1, live,
            "concept-op journal replay != snapshot path (value-in-op operands must \
             reproduce the Generated instance + tuned param byte-identically)"
        );
    }

    /// CONCEPTS.md §9 — `apply_concept_operation` journals + replays byte-
    /// identically. The op carries the production-RESOLVED `changes` map
    /// value-in-op (here `{sides: 7}`, the add_side result), so replay merges it
    /// without re-evaluating the operation's expression — the checkpoint_
    /// equivalence gate for the operations verb.
    #[test]
    fn operation_apply_concept_operation_replay_is_deterministic() {
        let setup = "rect_basic.svg";
        let setup_svg = read_fixture(&format!("svg/{}", setup));
        let mut model = Model::new(svg_to_document(&setup_svg), None);

        model.begin_txn();
        model.name_txn("place_concept_instance");
        apply_op(
            &mut model,
            &serde_json::json!({
                "op": "place_concept_instance",
                "concept_id": "regular_polygon",
                "params": { "sides": 6.0, "radius": 50.0 },
                "elem_id": "concept-1",
            }),
        );
        model.commit_txn();

        // add_side, resolved at production time to { sides: 7 }, journaled with
        // its op_id as metadata and the changes as the authoritative operand.
        model.begin_txn();
        model.name_txn("apply_concept_operation");
        apply_op(
            &mut model,
            &serde_json::json!({
                "op": "apply_concept_operation",
                "path": [0, 1],
                "op_id": "add_side",
                "changes": { "sides": 7.0 },
            }),
        );
        model.commit_txn();

        let live = <DocumentOps as OpWorld>::to_test_json(&model);
        assert!(
            live.contains("\"sides\":7"),
            "the operation merged sides=7: {live}"
        );

        let head = model.journal_head();
        let replay1 = replay_journal(setup, model.journal(), head);
        let replay2 = replay_journal(setup, model.journal(), head);
        assert_eq!(replay1, replay2, "apply_concept_operation replay is non-deterministic");
        assert_eq!(
            replay1, live,
            "apply_concept_operation journal replay != snapshot path"
        );
    }

    /// CONCEPTS.md §10 — `promote_to_concept` journals + replays byte-identically.
    /// Every operand is value-in-op (the detection ran at production time): the
    /// concept id, the recovered params, and the placement transform are baked
    /// into the op, so replay rebuilds the SAME `Generated` element that replaced
    /// the raw polygon — the checkpoint_equivalence gate for the promote verb.
    #[test]
    fn operation_promote_to_concept_replay_is_deterministic() {
        let setup = "polygon_basic.svg";
        let setup_svg = read_fixture(&format!("svg/{}", setup));
        let mut model = Model::new(svg_to_document(&setup_svg), None);

        model.begin_txn();
        model.name_txn("promote_to_concept");
        apply_op(
            &mut model,
            &serde_json::json!({
                "op": "promote_to_concept",
                "path": [0, 0],
                "concept_id": "regular_polygon",
                "params": { "sides": 3.0, "radius": 50.0 },
                "transform": [1.0, 0.0, 0.0, 1.0, 48.0, 32.0],
            }),
        );
        model.commit_txn();

        let live = <DocumentOps as OpWorld>::to_test_json(&model);
        assert!(
            live.contains("\"concept\":\"regular_polygon\"")
                && live.contains("\"kind\":\"generated\""),
            "the raw polygon was promoted to a Generated instance: {live}"
        );

        let head = model.journal_head();
        let replay1 = replay_journal(setup, model.journal(), head);
        let replay2 = replay_journal(setup, model.journal(), head);
        assert_eq!(replay1, replay2, "promote_to_concept replay is non-deterministic");
        assert_eq!(
            replay1, live,
            "promote_to_concept journal replay != snapshot path (value-in-op concept \
             id + params + transform must rebuild the Generated byte-identically)"
        );
    }

    /// CONCEPTS.md §10 — the generator and fitter are inverses (the round-trip
    /// property). Generate a `regular_polygon`'s vertices, feed them back through
    /// the SAME concept's fitter, and assert it recovers `[sides, radius, 0, 0, 0]`
    /// (canonical placement: origin-centred, first vertex on +x ⇒ rotation 0).
    /// Both expressions are read from the compiled registry, so this pins that a
    /// concept's two halves agree.
    #[test]
    fn generator_fitter_round_trip() {
        use crate::interpreter::expr;
        use crate::interpreter::expr_types::Value;
        use crate::interpreter::workspace::Workspace;

        let ws = Workspace::load().expect("workspace loads");
        let concept = ws.concept("regular_polygon").expect("regular_polygon registered");
        let generator = concept["generator"].as_str().unwrap();
        let fitter = concept["fitter"].as_str().unwrap();

        for (sides, radius) in [(6.0, 50.0), (4.0, 10.0), (5.0, 25.0)] {
            // Generate the canonical points.
            let gctx = serde_json::json!({ "param": { "sides": sides, "radius": radius } });
            let pts = match expr::eval(generator, &gctx) {
                Value::List(items) => serde_json::Value::Array(items),
                other => panic!("generator returned non-list: {other:?}"),
            };
            // Fit them back.
            let fctx = serde_json::json!({ "shape": { "points": pts } });
            let recovered = match expr::eval(fitter, &fctx) {
                Value::List(items) => items,
                other => panic!("fitter returned non-list for sides={sides}: {other:?}"),
            };
            let nums: Vec<f64> = recovered.iter().map(|v| v.as_f64().unwrap()).collect();
            let expected = [sides, radius, 0.0, 0.0, 0.0];
            assert_eq!(nums.len(), expected.len(), "fitter arity for sides={sides}");
            for (i, (g, e)) in nums.iter().zip(expected.iter()).enumerate() {
                assert!(
                    (g - e).abs() < 1e-9,
                    "round-trip sides={sides} radius={radius} output[{i}]: \
                     expected {e}, got {g}"
                );
            }
        }
    }

    /// Group/layer wrapping verbs (OP_LOG.md §9 Phase P5): the highest-structural-
    /// complexity verbs. Each is a MULTI-STEP mutation that must replay as ONE
    /// deterministic op:
    ///   - `wrap_in_group` collects the elements at `paths` in document order,
    ///     reverse-deletes them, then inserts a new Group (carrying them as
    ///     children) at the TOPMOST source index under the shared parent. The op
    ///     carries the RESOLVED plain index arrays (`[[..],..]`) and, value-in-op,
    ///     an optional literal container `id`.
    ///   - `wrap_in_layer` is parallel but appends a new top-level Layer carrying
    ///     the RESOLVED name LITERAL (never the `next_layer_name` expr — replay
    ///     must not re-derive a possibly-colliding name) and an optional literal id.
    ///   - `unpack_group_at` extracts a Group's children, deletes the group, and
    ///     re-inserts the children at the vacated position with ascending indices
    ///     (children keep their ids — no minting).
    /// The checkpoint_equivalence gate (run by `assert_operation_test`) proves the
    /// multi-step reconstructs the EXACT tree — child order, deletion order, and
    /// insertion index all deterministic from the op — byte-identically on the
    /// replay path. Malformed paths / missing groups SKIP (records nothing) without
    /// panicking; an empty `paths` is a no-op that journals nothing.
    #[test]
    fn operation_wrap_in_group() {
        run_operation_fixture("operations/wrap_in_group.json");
    }

    #[test]
    fn operation_wrap_in_layer() {
        run_operation_fixture("operations/wrap_in_layer.json");
    }

    #[test]
    fn operation_unpack_group_at() {
        run_operation_fixture("operations/unpack_group_at.json");
    }

    /// OP_LOG.md §9 Phase P5 — Fork-4 targets: `wrap_in_group` / `wrap_in_layer`
    /// record the wrapped element ids PLUS the container id when the op assigns one
    /// (value-in-op). `unpack_group_at` records the unpacked children's ids. The
    /// byte-gate ignores targets, so this is the only place it is pinned.
    #[test]
    fn operation_wrap_unpack_records_id_targets() {
        // wrap_in_group with id "grp-1": wrapped rects are id-less (two_rects.svg),
        // so targets is just the assigned group id.
        let cases: &[(&str, &str, &str, Vec<&str>)] = &[
            ("operations/wrap_in_group.json", "wrap_in_group_with_id", "wrap_in_group",
                vec!["grp-1"]),
            ("operations/wrap_in_layer.json", "wrap_in_layer_with_id", "wrap_in_layer",
                vec!["lyr-9"]),
        ];
        for (fixture, name, expected_verb, expected_targets) in cases {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            let tc = tests.as_array().unwrap().iter()
                .find(|t| t["name"].as_str() == Some(name))
                .unwrap_or_else(|| panic!("fixture case {name} not found"));
            let model = run_operation_model(tc);
            let last = model.journal().last().expect("a committed transaction");
            assert_eq!(last.ops.len(), 1, "{name}: one wrap op journaled");
            assert_eq!(last.ops[0].op, *expected_verb, "{name}: the journaled verb");
            let expected: Vec<String> = expected_targets.iter().map(|s| s.to_string()).collect();
            assert_eq!(last.ops[0].targets, expected,
                "{name}: targets carry wrapped ids + the assigned container id");
        }
    }

    /// OP_LOG.md §9 Phase P5 — malformed/no-op cases journal NOTHING (the op never
    /// reaches record_op when nothing changed). Proves the hardened param parse +
    /// effective-change guard: a malformed `paths`, an empty `paths`, a non-Group
    /// target, and a missing path each leave the journal empty.
    #[test]
    fn operation_wrap_unpack_noop_journals_nothing() {
        let cases: &[(&str, &str)] = &[
            ("operations/wrap_in_group.json", "wrap_in_group_malformed_paths_skips"),
            ("operations/wrap_in_group.json", "wrap_in_group_empty_paths_noop"),
            ("operations/wrap_in_layer.json", "wrap_in_layer_malformed_paths_skips"),
            ("operations/wrap_in_layer.json", "wrap_in_layer_empty_paths_noop"),
            ("operations/unpack_group_at.json", "unpack_group_at_non_group_noop"),
            ("operations/unpack_group_at.json", "unpack_group_at_missing_path_noop"),
            ("operations/unpack_group_at.json", "unpack_group_at_malformed_path_skips"),
        ];
        for (fixture, name) in cases {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            let tc = tests.as_array().unwrap().iter()
                .find(|t| t["name"].as_str() == Some(name))
                .unwrap_or_else(|| panic!("fixture case {name} not found"));
            let model = run_operation_model(tc);
            // A no-op/malformed wrap mutates nothing, so the bracketing transaction
            // is empty — and an empty transaction is dropped on commit (the
            // commit_txn no-op rule, OP_LOG.md §9). The journal is therefore empty.
            assert!(model.journal().is_empty(),
                "{name}: a no-op/malformed wrap must journal NOTHING (got {:?})",
                model.journal());
        }
    }

    /// OP_LOG.md §9 Phase P5 — multi-step replay determinism: the SAME journal
    /// replays to the SAME document TWICE. The multi-step reconstruction (sort
    /// paths, reverse-delete, build container, insert at topmost index) is a pure
    /// deterministic function of the recorded op — child order, deletion order, and
    /// insertion index are all fixed by the op, with no entropy and no re-derived
    /// name. Covers all three wrapping verbs.
    #[test]
    fn operation_wrap_unpack_replay_is_deterministic() {
        for fixture in &[
            "operations/wrap_in_group.json",
            "operations/wrap_in_layer.json",
            "operations/unpack_group_at.json",
        ] {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            for tc in tests.as_array().unwrap() {
                let model = run_operation_model(tc);
                let setup = tc["setup_svg"].as_str().unwrap();
                let head = model.journal_head();
                let replay1 = replay_journal(setup, model.journal(), head);
                let replay2 = replay_journal(setup, model.journal(), head);
                assert_eq!(
                    replay1, replay2,
                    "replay of '{}' is non-deterministic (the multi-step wrap must \
                     reconstruct the tree byte-identically from the op)",
                    tc["name"].as_str().unwrap()
                );
            }
        }
    }

    /// OP_LOG.md §9 Phase P6 — `set_attr_on_selection` (a Model-runner verb,
    /// effects.rs): applies one brush attribute (`stroke_brush` /
    /// `stroke_brush_overrides`) to every selected element through the SHARED
    /// `apply_set_attr_on_selection` helper. The op carries the RESOLVED `attr`
    /// + `value` LITERAL (replay has no eval context; an empty `value` string
    /// encodes the clear case). Covers: set a brush slug, set overrides on top,
    /// clear (empty value ⇒ None), and the hardened skips (unknown attr / missing
    /// value). Byte-gated by `checkpoint_equivalence` (`assert_operation_test`).
    ///
    /// NOTE: `document_to_test_json` does NOT serialize `stroke_brush` /
    /// `stroke_brush_overrides`, so the canonical-document byte-gate is BLIND to
    /// these fields (the gate still proves the rest of the doc + selection
    /// replay identically). The dedicated `operation_set_attr_pins_stroke_brush`
    /// test below reads the PathElem fields DIRECTLY so the actual brush mutation
    /// is pinned on both the live and replay paths.
    #[test]
    fn operation_set_attr_on_selection() {
        run_operation_fixture("operations/set_attr_on_selection.json");
    }

    /// The fill/stroke widget's Gradient button's op (GRADIENT.md §Fill-type
    /// coupling): each selected member takes its own seed on the active
    /// attribute (red rect, none path; a line has no fill gradient), a second
    /// op promotes nothing more, a missing `fill_on_top` skips.
    #[test]
    fn operation_promote_to_gradient() {
        run_operation_fixture("operations/promote_to_gradient.json");
    }

    /// The Color button's demote (GRADIENT.md §Demotion to solid): promote then
    /// demote restores each member's solid (a none fill ends on its seed's
    /// first stop, black); with no gradient, nothing; a missing `fill_on_top`
    /// skips.
    #[test]
    fn operation_demote_to_solid() {
        run_operation_fixture("operations/demote_to_solid.json");
    }

    /// OP_LOG.md §9 Phase P6 — pin the ACTUAL stroke_brush mutation (the
    /// canonical-document gate is blind to it). Reads the PathElem fields after
    /// both the live run AND a journal replay, asserting they agree and carry the
    /// resolved literal. Also pins the clear case (empty value ⇒ None on both
    /// live + replay).
    #[test]
    fn operation_set_attr_pins_stroke_brush() {
        use crate::geometry::element::Element;
        // Helper: the brush slug + overrides on the single path at [0,0].
        fn brush_of(model: &Model) -> (Option<String>, Option<String>) {
            match model.document().get_element(&vec![0, 0]) {
                Some(Element::Path(p)) =>
                    (p.stroke_brush.clone(), p.stroke_brush_overrides.clone()),
                _ => panic!("expected a Path at [0,0]"),
            }
        }
        let json_str = read_fixture("operations/set_attr_on_selection.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        let find = |name: &str| -> serde_json::Value {
            tests.as_array().unwrap().iter()
                .find(|t| t["name"].as_str() == Some(name))
                .unwrap_or_else(|| panic!("case {name} not found")).clone()
        };

        // (1) set a brush slug.
        let tc = find("set_attr_on_selection_stroke_brush");
        let model = run_operation_model(&tc);
        let live = brush_of(&model);
        assert_eq!(live, (Some("charcoal".to_string()), None),
            "the brush slug is applied to the selected path");
        // The same fields survive a journal replay (the op carried the literal).
        let replay = replay_model(&tc, &model);
        assert_eq!(brush_of(&replay), live,
            "journal replay re-applies the same brush slug (checkpoint_equivalence \
             over a field the canonical JSON omits)");

        // (2) set overrides on top of the slug.
        let tc = find("set_attr_on_selection_overrides");
        let model = run_operation_model(&tc);
        let live = brush_of(&model);
        assert_eq!(live,
            (Some("charcoal".to_string()), Some("{\"angle\":42}".to_string())),
            "overrides ride on top of the slug");
        let replay = replay_model(&tc, &model);
        assert_eq!(brush_of(&replay), live, "replay re-applies slug + overrides");

        // (3) clear (empty value ⇒ None) — an effective change (the brush was set).
        let tc = find("set_attr_on_selection_clear");
        let model = run_operation_model(&tc);
        let live = brush_of(&model);
        assert_eq!(live, (None, None),
            "an empty value clears the brush (None)");
        let replay = replay_model(&tc, &model);
        assert_eq!(brush_of(&replay), live, "replay re-applies the clear");

        // (4) LINEPROMOTE — a Line receiving a brush is PROMOTED to a Path that
        // carries the resolved slug. The canonical JSON already gates the type
        // flip + geometry; here we pin the brush field itself (which that JSON
        // omits) on both the live + replay paths.
        let tc = find("set_attr_on_selection_line_promotes_to_path");
        let model = run_operation_model(&tc);
        match model.document().get_element(&vec![0, 0]) {
            Some(Element::Path(p)) => {
                assert_eq!(p.stroke_brush, Some("charcoal".to_string()),
                    "the promoted Path carries the brush slug");
                assert_eq!(p.d, vec![
                    crate::geometry::element::PathCommand::MoveTo { x: 0.0, y: 0.0 },
                    crate::geometry::element::PathCommand::LineTo { x: 36.0, y: 18.0 },
                ], "the promoted geometry is MoveTo(x1,y1)+LineTo(x2,y2)");
                assert_eq!(p.common.id.as_deref(), Some("line-1"),
                    "identity (id) survives the promotion");
            }
            other => panic!("a brushed Line must become a Path, got {other:?}"),
        }
        let replay = replay_model(&tc, &model);
        assert!(matches!(replay.document().get_element(&vec![0, 0]), Some(Element::Path(_))),
            "journal replay reproduces the Line→Path promotion");
    }

    /// Build the journal-replay Model for a fixture's whole journal (re-derives
    /// from `setup_svg`, applies every committed op via `op_apply`). Distinct
    /// from `replay_journal` (which returns canonical JSON) — this returns the
    /// Model so a test can read fields the canonical JSON omits.
    fn replay_model(tc: &serde_json::Value, live: &Model) -> Model {
        let setup_svg = read_fixture(&format!("svg/{}",
            tc["setup_svg"].as_str().unwrap()));
        let doc = svg_to_document(&setup_svg);
        let mut model = Model::new(doc, None);
        for txn in &live.journal()[0..live.journal_head()] {
            for op in &txn.ops {
                crate::document::op_apply::op_apply(&mut model, &op.params)
                    .expect("journal replay: journals only contain succeeded ops");
            }
        }
        model
    }

    /// OP_LOG.md §9 Phase P6 — Fork-4 targets: `set_attr_on_selection` records
    /// the PRE-mutation selection ids (resolved BEFORE the mutation, matching
    /// copy/move). The byte-gate ignores targets, so this is the only place it is
    /// pinned. The setup selects the single path with id "path-1".
    #[test]
    fn operation_set_attr_records_selection_targets() {
        let json_str = read_fixture("operations/set_attr_on_selection.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        let tc = tests.as_array().unwrap().iter()
            .find(|t| t["name"].as_str() == Some("set_attr_on_selection_stroke_brush"))
            .unwrap();
        let model = run_operation_model(tc);
        // The outer harness transaction holds both the select_rect (selection,
        // serialized state) and the set_attr op; the LAST op is the brush set.
        let last_txn = model.journal().last().expect("a committed transaction");
        let attr_op = last_txn.ops.iter()
            .find(|o| o.op == "set_attr_on_selection")
            .expect("the set_attr_on_selection op is journaled");
        assert_eq!(attr_op.targets, vec!["path-1".to_string()],
            "targets carry the pre-mutation selection ids");
        assert_eq!(attr_op.params["attr"], "stroke_brush");
        assert_eq!(attr_op.params["value"], "charcoal",
            "the op carries the RESOLVED value literal");
    }

    /// OP_LOG.md §9 Phase P6 — hardened skips journal NO `set_attr_on_selection`
    /// op (unknown attr / missing value). The select_rect still records (it
    /// changes selection), so the transaction is non-empty; the set_attr op
    /// simply never reaches `record_op`.
    #[test]
    fn operation_set_attr_skips_journal_nothing() {
        for name in &[
            "set_attr_on_selection_unknown_attr_skips",
            "set_attr_on_selection_missing_value_skips",
        ] {
            let json_str = read_fixture("operations/set_attr_on_selection.json");
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            let tc = tests.as_array().unwrap().iter()
                .find(|t| t["name"].as_str() == Some(*name))
                .unwrap_or_else(|| panic!("case {name} not found"));
            let model = run_operation_model(tc);
            let has_attr_op = model.journal().iter()
                .flat_map(|t| t.ops.iter())
                .any(|o| o.op == "set_attr_on_selection");
            assert!(!has_attr_op,
                "{name}: a hardened-skip case journals NO set_attr_on_selection op");
        }
    }

    /// OP_LOG.md §9 Phase P3 — replay determinism: the SAME journal (with its
    /// literal minted ids) replays to the SAME document TWICE. This is the heart
    /// of the value-in-op id strategy: even though the original mint was entropic,
    /// replay is a pure deterministic function of the recorded journal (no
    /// entropy / no collision-retry on the op_apply path). Covers BOTH id-minting
    /// verbs.
    #[test]
    fn operation_artboard_create_duplicate_replay_is_deterministic() {
        for fixture in &[
            "operations/artboard_create.json",
            "operations/artboard_duplicate.json",
        ] {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            for tc in tests.as_array().unwrap() {
                let model = run_operation_model(tc);
                let setup = tc["setup_svg"].as_str().unwrap();
                let head = model.journal_head();
                let replay1 = replay_journal(setup, model.journal(), head);
                let replay2 = replay_journal(setup, model.journal(), head);
                assert_eq!(
                    replay1, replay2,
                    "replay of '{}' is non-deterministic (op_apply must never \
                     mint/tap entropy on the id-minting verbs)",
                    tc["name"].as_str().unwrap()
                );
            }
        }
    }

    // ---------------------------------------------------------------
    // OP_LOG.md §9 Phase P7 — the transform trio (scale / rotate / shear)
    // ---------------------------------------------------------------

    /// Phase P7 — the transform trio journals the CONFIRM apply through
    /// `op_apply` as one transform op carrying the RESOLVED matrix params (the
    /// factors/angle/axis, the resolved reference point rx/ry, and the scale
    /// flags). The op_apply replay arms call the SAME shared helpers
    /// (`apply_scale`/`apply_rotate`/`apply_shear`) as the production confirm
    /// path, so the matrix compose is byte-identical and the
    /// checkpoint_equivalence gate (`assert_operation_test`) proves each journaled
    /// op replays byte-identically to the snapshot-path document. Identity
    /// transforms (sx=sy=1 / angle=0) journal NOTHING (the no-op short-circuit).
    #[test]
    fn operation_transform_scale() {
        run_operation_fixture("operations/transform_scale.json");
    }

    /// Route 4 slice 5: `scale_transform` with `wrap: true` wraps the rect,
    /// absorbs a same-flag scale (also over a move's translation), and nests
    /// under a different flag. Twin: JasSwift `operationTransformScaleWrapped`.
    #[test]
    fn operation_transform_scale_wrapped() {
        run_operation_fixture("operations/transform_scale_wrapped.json");
    }

    #[test]
    fn operation_transform_rotate() {
        run_operation_fixture("operations/transform_rotate.json");
    }

    #[test]
    fn operation_transform_shear() {
        run_operation_fixture("operations/transform_shear.json");
    }

    /// Phase P7 — the copy=true variant journals TWO ops in one transaction:
    /// `copy_selection` (duplicate, born id-less) THEN the transform op (applied
    /// to the duplicate). The byte-gate proves the original stays untouched and
    /// the copy carries the composed matrix.
    #[test]
    fn operation_transform_copy() {
        run_operation_fixture("operations/transform_copy.json");
    }

    /// Phase P7 — replay determinism: the SAME journal replays to the SAME
    /// document TWICE. The matrix compose is a pure deterministic function of the
    /// recorded op (resolved literals only — no state, no entropy, no drag
    /// coordinates). Covers all three verbs + the copy variant.
    #[test]
    fn operation_transform_replay_is_deterministic() {
        for fixture in &[
            "operations/transform_scale.json",
            "operations/transform_scale_wrapped.json",
            "operations/transform_rotate.json",
            "operations/transform_shear.json",
            "operations/transform_copy.json",
        ] {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            for tc in tests.as_array().unwrap() {
                let model = run_operation_model(tc);
                let setup = tc["setup_svg"].as_str().unwrap();
                let head = model.journal_head();
                let replay1 = replay_journal(setup, model.journal(), head);
                let replay2 = replay_journal(setup, model.journal(), head);
                assert_eq!(
                    replay1, replay2,
                    "replay of '{}' is non-deterministic (the transform matrix must \
                     compose byte-identically from the resolved-literal op)",
                    tc["name"].as_str().unwrap()
                );
            }
        }
    }

    /// Read the production action-bundle (`workspace/workspace.json`) and return
    /// the named action's `effects` array. The native apps load this bundle (not
    /// the YAML), so driving these effects exercises the REAL confirm/preview
    /// paths exactly as production does.
    fn bundle_action_effects(action: &str) -> Vec<serde_json::Value> {
        let bundle = std::fs::read_to_string("../workspace/workspace.json")
            .expect("read workspace.json bundle");
        let v: serde_json::Value = serde_json::from_str(&bundle).expect("parse bundle");
        v["actions"][action]["effects"]
            .as_array()
            .unwrap_or_else(|| panic!("action {action} has no effects array"))
            .clone()
    }

    /// Build a Model from `rect_with_id.svg` with the single rect (id "rect-1")
    /// selected — the common setup for the production-route transform tests.
    ///
    /// The selection is established through a JOURNALED `select_rect` op in its own
    /// committed transaction (not an out-of-band Controller call), so
    /// checkpoint_equivalence can replay it: selection is serialized Document state
    /// (OP_LOG.md §7), and `copy_selection` reads it on replay. This mirrors a real
    /// session, where a prior journaled select established the selection before the
    /// transform dialog opened.
    fn transform_production_model() -> Model {
        let svg = read_fixture("svg/rect_with_id.svg");
        let mut model = Model::new(svg_to_document(&svg), None);
        model.begin_txn();
        crate::document::op_apply::op_apply(&mut model, &serde_json::json!({
            "op": "select_rect", "x": 0, "y": 0, "width": 96, "height": 96,
            "extend": false,
        }))
        .expect("known-good select_rect op must apply Ok");
        model.commit_txn();
        model
    }

    /// Drive an action's effects through the REAL `run_effects` with the given
    /// resolved `param.*` context, stamping `action` as the txn name (matching
    /// production's `name_txn`).
    fn run_transform_action(model: &mut Model, action: &str, params: serde_json::Value) {
        use crate::interpreter::effects::run_effects;
        use crate::interpreter::state_store::StateStore;
        let effects = bundle_action_effects(action);
        let ctx = serde_json::json!({ "param": params });
        let mut store = StateStore::new();
        run_effects(&effects, &ctx, &mut store, Some(model), None, None, Some(action));
    }

    /// Phase P7 — the PRODUCTION confirm path. Drives the REAL
    /// `scale_options_confirm` / `rotate_options_confirm` / `shear_options_confirm`
    /// actions from the bundle and asserts:
    ///  (a) exactly ONE transform op is journaled (copy=false);
    ///  (b) the op carries the RESOLVED params — rx/ry literals (resolved from the
    ///      selection-bounds center, NOT transient state), the factors/angle, and
    ///      (scale) the flags;
    ///  (c) the live document is transformed;
    ///  (d) checkpoint_equivalence holds (the journaled op replays to the same doc).
    #[test]
    fn production_transform_confirm_journals_one_op_with_resolved_params() {
        // (scale) uniform 200%, copy=false. The 96×96 (px) rect parses to 72×72
        // in internal pt units (SVG px→pt ×0.75), so the selection-bounds center
        // is (36, 36) ⇒ rx/ry resolve to 36 — the REAL geometric center, NOT any
        // transient state. (That the resolved literal is 36, not 48, is itself the
        // proof the reference point is resolved from the live selection geometry.)
        {
            let mut model = transform_production_model();
            run_transform_action(&mut model, "scale_options_confirm", serde_json::json!({
                "uniform": true, "uniform_pct": 200.0,
                "horizontal_pct": 100.0, "vertical_pct": 100.0,
                "scale_strokes": true, "scale_corners": false,
                "preview": false, "copy": false,
            }));
            let txn = model.journal().last().expect("a committed transaction");
            let ops: Vec<&str> = txn.ops.iter().map(|o| o.op.as_str()).collect();
            assert_eq!(ops, vec!["scale_transform"],
                "confirm journals exactly one scale_transform op (copy=false)");
            let p = &txn.ops[0].params;
            assert_eq!(p["sx"], 2.0, "resolved sx literal");
            assert_eq!(p["sy"], 2.0, "resolved sy literal");
            assert_eq!(p["rx"], 36.0, "rx resolved to the selection-bounds center literal");
            assert_eq!(p["ry"], 36.0, "ry resolved to the selection-bounds center literal");
            assert_eq!(p["scale_strokes"], true, "resolved scale_strokes flag literal");
            assert_eq!(p["scale_corners"], false, "resolved scale_corners flag literal");
            assert_eq!(p["wrap"], true, "route 4 slice 5: the op records that it wraps");
            assert_eq!(txn.ops[0].targets, vec!["rect-1".to_string()],
                "targets carry the pre-mutation selection id");
            // (c) the live document is scaled: route 4 slice 5 wraps the rect.
            assert!(wrapped_at(&model, &[0, 0]),
                "the selected rect is wrapped in a Transformed after confirm");
            // (d) checkpoint_equivalence.
            assert_confirm_replay_equivalent(&model);
        }
        // (rotate) 30° around the bounds center.
        {
            let mut model = transform_production_model();
            run_transform_action(&mut model, "rotate_options_confirm", serde_json::json!({
                "angle": 30.0, "preview": false, "copy": false,
            }));
            let txn = model.journal().last().expect("a committed transaction");
            let ops: Vec<&str> = txn.ops.iter().map(|o| o.op.as_str()).collect();
            assert_eq!(ops, vec!["rotate_transform"], "one rotate_transform op");
            let p = &txn.ops[0].params;
            assert_eq!(p["angle"], 30.0, "resolved angle literal");
            assert_eq!(p["rx"], 36.0, "rx resolved literal");
            assert_eq!(p["ry"], 36.0, "ry resolved literal");
            assert_eq!(txn.ops[0].targets, vec!["rect-1".to_string()]);
            assert!(transformed_at(&model, &[0, 0]));
            assert_confirm_replay_equivalent(&model);
        }
        // (shear) 20° horizontal around the bounds center.
        {
            let mut model = transform_production_model();
            run_transform_action(&mut model, "shear_options_confirm", serde_json::json!({
                "angle": 20.0, "axis": "horizontal", "axis_angle": 0.0,
                "preview": false, "copy": false,
            }));
            let txn = model.journal().last().expect("a committed transaction");
            let ops: Vec<&str> = txn.ops.iter().map(|o| o.op.as_str()).collect();
            assert_eq!(ops, vec!["shear_transform"], "one shear_transform op");
            let p = &txn.ops[0].params;
            assert_eq!(p["angle"], 20.0, "resolved angle literal");
            assert_eq!(p["axis"], "horizontal", "resolved axis literal");
            assert_eq!(p["axis_angle"], 0.0, "resolved axis_angle literal");
            assert_eq!(p["rx"], 36.0, "rx resolved literal");
            assert_eq!(p["ry"], 36.0, "ry resolved literal");
            assert_eq!(txn.ops[0].targets, vec!["rect-1".to_string()]);
            assert!(transformed_at(&model, &[0, 0]));
            assert_confirm_replay_equivalent(&model);
        }
    }

    /// Bug 17: the three dialogs work about the point they were opened for, in
    /// the preview as at OK, and about the middle of the selection (36, 36)
    /// when they were given none, whatever the tool's own point is.
    #[test]
    fn transform_dialogs_work_about_the_point_they_are_given() {
        use crate::interpreter::effects::run_effects;
        use crate::interpreter::state_store::StateStore;
        use serde_json::{json, Value};
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let values = [
            ("scale", json!({"uniform": true, "uniform_pct": 200.0, "horizontal_pct": 100.0, "vertical_pct": 100.0,
                             "scale_strokes": true, "scale_corners": false})),
            ("rotate", json!({"angle": 30.0})),
            ("shear", json!({"angle": 20.0, "axis": "horizontal", "axis_angle": 0.0})),
        ];
        for (tool, values) in values {
            for (about, want) in [(json!([10.0, 20.0]), [10.0, 20.0]), (json!([null, null]), [36.0, 36.0])] {
                let mut fields = values.as_object().unwrap().clone();
                fields.extend([("preview".to_string(), json!(true)),
                               ("about_x".to_string(), about[0].clone()), ("about_y".to_string(), about[1].clone())]);
                let mut store = StateStore::new();
                store.set("transform_reference_point", json!([1.0, 2.0]));

                let mut shown = transform_production_model();
                shown.capture_preview_snapshot();
                store.init_dialog(&format!("{tool}_options"), fields.clone().into_iter().collect(), None);
                run_effects(&bundle_action_effects(&format!("{tool}_options_preview")), &json!({}), &mut store,
                            Some(&mut shown), Some(ws.actions()), Some(ws.dialogs()), None);

                let mut done = transform_production_model();
                fields.insert("copy".into(), json!(false));
                run_effects(&bundle_action_effects(&format!("{tool}_options_confirm")), &json!({"param": Value::Object(fields)}),
                            &mut store, Some(&mut done), Some(ws.actions()), Some(ws.dialogs()), None);
                let p = &done.journal().last().expect("OK journals").ops[0].params;
                assert_eq!([p["rx"].as_f64().unwrap(), p["ry"].as_f64().unwrap()], want, "{tool} about {about}");
                assert_eq!(shown.document().layers, done.document().layers, "{tool}: the preview shows what OK does");
            }
        }
    }

    /// Phase P7 — the PREVIEW path STAYS OUT-OF-BAND (OP_LOG.md §8). Drives the
    /// REAL preview actions (`scale_options_preview` etc., which the dialog's
    /// on_change hook fires) and asserts NO transform op is journaled — the
    /// preview re-applies through the unbracketed preview-snapshot channel and the
    /// journal stays empty. The live document IS still mutated (the preview is
    /// visible) — only the JOURNAL is untouched.
    #[test]
    fn production_transform_preview_does_not_journal() {
        // Drive the preview through a dialog scope carrying non-identity values
        // (so the preview re-apply is a REAL mutation, not a trivial identity
        // no-op that journals nothing for the wrong reason). The preview exprs
        // read `dialog.*`; we seed them into the store and run the bundle's
        // preview effects directly.
        use crate::interpreter::effects::run_effects;
        use crate::interpreter::state_store::StateStore;
        use std::collections::HashMap;
        let cases: &[(&str, &str, &[(&str, serde_json::Value)])] = &[
            ("scale_options_preview", "scale_options", &[
                ("uniform", serde_json::json!(true)),
                ("uniform_pct", serde_json::json!(200.0)),
            ]),
            ("rotate_options_preview", "rotate_options", &[
                ("angle", serde_json::json!(30.0)),
            ]),
            ("shear_options_preview", "shear_options", &[
                ("angle", serde_json::json!(20.0)),
                ("axis", serde_json::json!("horizontal")),
                ("axis_angle", serde_json::json!(0.0)),
            ]),
        ];
        for (action, dialog_id, dialog_state) in cases {
            let mut model = transform_production_model();
            // The dialog open captures a preview snapshot; the preview action's
            // doc.preview.restore then has a base to restore.
            model.capture_preview_snapshot();
            let mut store = StateStore::new();
            // Open the dialog scope so the preview exprs (`dialog.*`) resolve to
            // the non-identity values the user has typed in, with Preview checked.
            let mut defaults: HashMap<String, serde_json::Value> = HashMap::new();
            defaults.insert("preview".into(), serde_json::json!(true));
            for (key, value) in dialog_state.iter() {
                defaults.insert(key.to_string(), value.clone());
            }
            store.init_dialog(dialog_id, defaults, None);
            let effects = bundle_action_effects(action);
            run_effects(&effects, &serde_json::json!({}), &mut store,
                Some(&mut model), None, None, Some(action));
            // The live document IS mutated (the preview is visible) ...
            // Scale wraps (route 4 slice 5); rotate and shear store a transform.
            let changed = if action.starts_with("scale") { wrapped_at(&model, &[0, 0]) } else { transformed_at(&model, &[0, 0]) };
            assert!(changed,
                "{action}: the preview re-apply does mutate the live document");
            // ... but NO transform op is journaled — the preview is out-of-band.
            let has_transform_op = model.journal().iter()
                .flat_map(|t| t.ops.iter())
                .any(|o| matches!(o.op.as_str(),
                    "scale_transform" | "rotate_transform" | "shear_transform"));
            assert!(!has_transform_op,
                "{action}: the PREVIEW path must journal NO transform op \
                 (out-of-band preview channel, OP_LOG.md §8); journal={:?}",
                model.journal());
        }
    }

    /// Phase P7 — the copy=true composition. Drives the REAL confirm with
    /// copy=true and asserts the transaction journals exactly
    /// [copy_selection, <transform>] (TWO ops), the original is untouched, and the
    /// copy carries the matrix. checkpoint_equivalence holds.
    #[test]
    fn production_transform_copy_journals_two_ops() {
        let mut model = transform_production_model();
        run_transform_action(&mut model, "scale_options_confirm", serde_json::json!({
            "uniform": true, "uniform_pct": 200.0,
            "horizontal_pct": 100.0, "vertical_pct": 100.0,
            "scale_strokes": true, "scale_corners": false,
            "preview": false, "copy": true,
        }));
        let txn = model.journal().last().expect("a committed transaction");
        let ops: Vec<&str> = txn.ops.iter().map(|o| o.op.as_str()).collect();
        assert_eq!(ops, vec!["copy_selection", "scale_transform"],
            "copy=true journals [copy_selection, scale_transform] in ONE transaction");
        // copy_selection records the PRE-mutation source id; the transform op
        // records the duplicate's targets (born id-less ⇒ empty).
        assert_eq!(txn.ops[0].targets, vec!["rect-1".to_string()],
            "copy_selection.targets = pre-mutation source id");
        // The original rect (now at [0,0]) is untouched; the copy (at [0,1])
        // carries the transform.
        assert!(!transformed_at(&model, &[0, 0]) && !wrapped_at(&model, &[0, 0]),
            "the original is untouched by a copy-transform");
        assert!(wrapped_at(&model, &[0, 1]),
            "the duplicate is wrapped (route 4 slice 5)");
        assert_confirm_replay_equivalent(&model);
    }

    /// True iff the element at `path` carries a (non-None) common transform.
    /// Route 4 slice 5: a scale leaves a Transformed wrapper at the path.
    fn wrapped_at(model: &Model, path: &[usize]) -> bool {
        matches!(model.document().get_element(&path.to_vec()),
                 Some(crate::geometry::element::Element::Live(
                     crate::geometry::live::LiveVariant::Transformed(_))))
    }

    fn transformed_at(model: &Model, path: &[usize]) -> bool {
        model.document().get_element(&path.to_vec())
            .map(|e| e.common().transform.is_some())
            .unwrap_or(false)
    }

    /// checkpoint_equivalence (OP_LOG.md §6) for a production-confirm model:
    /// replaying the whole journal from the same setup must serialize
    /// byte-identically to the live document.
    fn assert_confirm_replay_equivalent(model: &Model) {
        let live = document_to_test_json(model.document());
        let replayed = replay_journal(
            "rect_with_id.svg", model.journal(), model.journal_head());
        assert_eq!(replayed, live,
            "checkpoint_equivalence: production confirm journal replay != live document");
    }

    /// Phase P7 — the LIVE-DRAG path. Drives the REAL scale tool handlers from the
    /// bundle (`on_mousedown` → `on_mousemove` → `on_mouseup`) with a faked event
    /// context, asserting:
    ///  - `on_mousemove` mutates NO document content and journals NOTHING (the
    ///    live preview is the bbox_ghost overlay, not a doc mutation — out-of-band);
    ///  - `on_mouseup` (the drag-release commit) journals exactly ONE
    ///    `scale_transform` op (joining the doc.snapshot transaction);
    ///  - checkpoint_equivalence holds for the dragged result.
    #[test]
    fn production_transform_drag_release_journals_one_op() {
        use crate::interpreter::effects::run_effects;
        use crate::interpreter::state_store::StateStore;
        let bundle = std::fs::read_to_string("../workspace/workspace.json")
            .expect("read bundle");
        let v: serde_json::Value = serde_json::from_str(&bundle).unwrap();
        let handler = |name: &str| -> Vec<serde_json::Value> {
            v["tools"]["scale"]["handlers"][name].as_array().unwrap().clone()
        };

        let mut model = transform_production_model();
        let mut store = StateStore::new();
        let journal_len_before = model.journal().len();

        // on_mousedown at (0,0): doc.snapshot + record press, mode='scaling'.
        // doc_x/doc_y mirror what pointer_event_payload supplies in the app
        // (here == x/y at the identity view); the move-guard + apply read
        // event.doc_x/doc_y (scale.yaml operates in document space).
        // The drag threshold is in pixels of the screen, so the view is asked.
        let down_ctx = serde_json::json!({
            "active_document": { "zoom_level": 1.0 },
            "event": { "x": 0.0, "y": 0.0, "doc_x": 0.0, "doc_y": 0.0, "modifiers": { "alt": false, "shift": false } }
        });
        run_effects(&handler("on_mousedown"), &down_ctx, &mut store,
            Some(&mut model), None, None, Some("scale_tool.on_mousedown"));

        // on_mousemove to (96, 96): updates cursor + moved=true. NO doc mutation,
        // NO journal entry (the preview is the overlay, out-of-band).
        let journal_len_after_down = model.journal().len();
        let move_ctx = serde_json::json!({
            "active_document": { "zoom_level": 1.0 },
            "event": { "x": 96.0, "y": 96.0, "doc_x": 96.0, "doc_y": 96.0, "modifiers": { "alt": false, "shift": false } }
        });
        run_effects(&handler("on_mousemove"), &move_ctx, &mut store,
            Some(&mut model), None, None, Some("scale_tool.on_mousemove"));
        assert!(!transformed_at(&model, &[0, 0]) && !wrapped_at(&model, &[0, 0]),
            "on_mousemove must NOT mutate the document (the preview is the overlay)");
        assert_eq!(model.journal().len(), journal_len_after_down,
            "on_mousemove journals NOTHING (out-of-band preview, OP_LOG.md §8)");

        // on_mouseup at (96, 96): the drag-release CONFIRM. Journals one
        // scale_transform op (joining the doc.snapshot transaction).
        let up_ctx = move_ctx.clone();
        run_effects(&handler("on_mouseup"), &up_ctx, &mut store,
            Some(&mut model), None, None, Some("scale_tool.on_mouseup"));
        assert!(wrapped_at(&model, &[0, 0]),
            "the drag-release commit wraps the selected rect (route 4 slice 5)");
        assert!(model.journal().len() > journal_len_before,
            "the drag release committed a transaction");
        let txn = model.journal().last().expect("the drag-release transaction");
        let ops: Vec<&str> = txn.ops.iter().map(|o| o.op.as_str()).collect();
        assert_eq!(ops, vec!["scale_transform"],
            "the drag release journals exactly one scale_transform op");
        assert_eq!(txn.ops[0].targets, vec!["rect-1".to_string()],
            "the drag-release op carries the pre-mutation selection id");
        assert_confirm_replay_equivalent(&model);
    }

    // ---------------------------------------------------------------
    // Workspace layout equivalence tests
    // (requires "web" feature for workspace module)
    // ---------------------------------------------------------------

    use crate::workspace::test_json::{
        workspace_to_test_json, test_json_to_workspace,
        state_defaults_json, shortcut_structure_json,
    };
    use crate::workspace::workspace::WorkspaceLayout;

    fn assert_workspace_fixture(name: &str, json: &str) {
        let expected = read_fixture(&format!("expected/{}.json", name));
        let expected = expected.trim();
        if json != expected {
            eprintln!("=== EXPECTED ({}) ===", name);
            eprintln!("{}", expected);
            eprintln!("=== ACTUAL ({}) ===", name);
            eprintln!("{}", json);
            panic!("Workspace test '{}' failed: canonical JSON mismatch", name);
        }
    }

    #[test]
    fn workspace_default_layout() {
        let layout = WorkspaceLayout::default_layout();
        let json = workspace_to_test_json(&layout);
        assert_workspace_fixture("workspace_default", &json);
    }

    #[test]
    fn workspace_default_with_panes() {
        let mut layout = WorkspaceLayout::default_layout();
        layout.ensure_pane_layout(1200.0, 800.0);
        let json = workspace_to_test_json(&layout);
        assert_workspace_fixture("workspace_default_with_panes", &json);
    }

    #[test]
    fn workspace_json_roundtrip() {
        for name in &["workspace_default", "workspace_default_with_panes"] {
            let fixture = read_fixture(&format!("expected/{}.json", name));
            let fixture = fixture.trim();
            let parsed = test_json_to_workspace(fixture);
            let reserialized = workspace_to_test_json(&parsed);
            assert_eq!(fixture, reserialized,
                "Workspace JSON roundtrip failed for '{}'", name);
        }
    }

    // ---------------------------------------------------------------
    // Workspace operation equivalence tests
    // ---------------------------------------------------------------

    use crate::workspace::workspace::{PaneId, PaneKind};

    /// Harness shim over the RUNTIME layout-op dispatcher (OP_LOG.md §12, Fork
    /// 5, Increment 3d-2). The per-verb mutation bodies — once duplicated here —
    /// now live in `crate::workspace::layout_apply::layout_apply`, which is the
    /// SAME dispatcher the production layout-mutation sites route through. The
    /// `workspace_operations/*.json` corpus replays through this shim, so harness
    /// and production exercise ONE dispatcher (the layout analogue of how the
    /// document corpus replays through `op_apply`). Kept as a thin wrapper so the
    /// existing `LayoutOps::apply` / `op_world_layout_envelope` call sites read
    /// unchanged.
    fn apply_workspace_op(layout: &mut WorkspaceLayout, op: &serde_json::Value) {
        crate::workspace::layout_apply::layout_apply(layout, op);
    }

    /// Layout op vocabulary (Fork 5; OP_LOG §12 "Layout-op unification").
    /// `State = WorkspaceLayout`; `apply` delegates to the harness-only,
    /// web-gated `apply_workspace_op` body unchanged and returns `Vec::new()`
    /// (layout ops carry no `common.id` targets); `to_test_json` delegates to
    /// `workspace_to_test_json`. This world is HARNESS-ONLY — `apply_workspace_op`
    /// is NOT promoted to runtime, there is NO layout journal / undo / gate; the
    /// layout fixture path keeps only its weaker serialize-and-compare
    /// round-trip. Conforming to `OpWorld` lets the layout fixture driver reuse
    /// the same `run_ops_test` runner the document world uses, so a third op
    /// vocabulary cannot entrench as a third bespoke driver.
    struct LayoutOps;
    impl OpWorld for LayoutOps {
        type State = WorkspaceLayout;
        fn apply(layout: &mut WorkspaceLayout, op: &serde_json::Value) -> Vec<String> {
            apply_workspace_op(layout, op);
            Vec::new()
        }
        fn to_test_json(layout: &WorkspaceLayout) -> String {
            workspace_to_test_json(layout)
        }
        fn verbs() -> &'static [&'static str] {
            &[
                "toggle_group_collapsed", "set_active_panel", "close_panel",
                "show_panel", "reorder_panel", "move_panel_to_group",
                "detach_group", "redock", "detach_panel", "set_floating_position",
                "bring_to_front", "snap_to_edge", "clamp_floating_docks", "set_pane_position", "tile_panes",
                "toggle_canvas_maximized", "resize_pane", "hide_pane",
                "show_pane", "bring_pane_to_front", "set_canvas_maximized",
                "toggle_pane", "set_dock_collapsed", "toggle_dock_collapsed",
            ]
        }
    }

    fn run_workspace_operation_test(tc: &serde_json::Value) -> String {
        let setup_name = tc["setup"].as_str().unwrap();
        let setup_json = read_fixture(&format!("expected/{}", setup_name));
        let mut layout = test_json_to_workspace(setup_json.trim());
        // Same unified runner the document world uses (Fork 5).
        run_ops_test::<LayoutOps>(&mut layout, tc["ops"].as_array().unwrap())
    }

    fn assert_workspace_operation_test(tc: &serde_json::Value) {
        let name = tc["name"].as_str().unwrap();
        let expected_file = tc["expected_json"].as_str().unwrap();
        let expected = read_fixture(&format!("workspace_operations/{}", expected_file));
        let expected = expected.trim();
        let actual = run_workspace_operation_test(tc);

        if actual != expected {
            eprintln!("=== EXPECTED ({}) ===", name);
            eprintln!("{}", expected);
            eprintln!("=== ACTUAL ({}) ===", name);
            eprintln!("{}", actual);
            panic!("Workspace operation test '{}' failed: canonical JSON mismatch", name);
        }
    }

    fn run_workspace_operation_fixture(fixture: &str) {
        let json_str = read_fixture(fixture);
        let tests: serde_json::Value = serde_json::from_str(&json_str)
            .unwrap_or_else(|e| panic!("Failed to parse {}: {}", fixture, e));
        for tc in tests.as_array().unwrap() {
            assert_workspace_operation_test(tc);
        }
    }

    /// Bootstrap: generate expected JSON for workspace operation tests.
    #[test]
    #[ignore]
    fn generate_workspace_operation_expected() {
        for fixture in &["workspace_operations/panel_ops.json",
                         "workspace_operations/pane_ops.json"] {
            let json_str = read_fixture(fixture);
            let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

            for tc in tests.as_array().unwrap() {
                let name = tc["name"].as_str().unwrap();
                let expected_file = tc["expected_json"].as_str().unwrap();
                let actual = run_workspace_operation_test(tc);
                let path = format!("{}/workspace_operations/{}", FIXTURES, expected_file);
                std::fs::write(&path, &actual)
                    .unwrap_or_else(|e| panic!("Failed to write {}: {}", path, e));
                eprintln!("Generated: {} -> {}", name, expected_file);
            }
        }
    }

    #[test]
    fn workspace_panel_ops() {
        run_workspace_operation_fixture("workspace_operations/panel_ops.json");
    }

    /// The edge-dock law over an APP's own canvas cell (WORKSPACE.md "Where
    /// each edge dock is drawn", jas 823): each row builds a layout, passes a
    /// cell, and pins the rectangles `edge_rects_reply` answers, the body of
    /// `jas_layout_edge_rects`. One row's cell differs from the held pane
    /// layout, so an answer cut from the held layout instead of the cell reds.
    #[test]
    fn workspace_edge_dock_rects() {
        let tests: serde_json::Value =
            serde_json::from_str(&read_fixture("workspace_operations/edge_dock_rects.json")).unwrap();
        let mut rows = 0;
        for tc in tests.as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let setup = read_fixture(&format!("expected/{}", tc["setup"].as_str().unwrap()));
            let mut layout = test_json_to_workspace(setup.trim());
            for op in tc["ops"].as_array().unwrap() {
                let before = workspace_to_test_json(&layout);
                apply_workspace_op(&mut layout, op);
                assert_ne!(workspace_to_test_json(&layout), before, "{name}: {} changed nothing", op["op"]);
            }
            let got = crate::workspace::edge_dock::edge_rects_reply(&layout, &tc["cell"])
                .unwrap_or_else(|(class, detail)| panic!("{name}: refused {class} {detail}"));
            assert_eq!(got["edge_rects"], tc["expected"], "{name}");
            rows += 1;
        }
        assert!(rows >= 4, "the edge-dock corpus replayed only {rows} rows");
    }

    /// Every op in the panel corpus CHANGES the layout. `layout_apply` skips an
    /// unknown verb silently, so a row whose verb is not wired would replay as
    /// a no-op, and a golden generated from that replay would pin the no-op.
    #[test]
    fn workspace_panel_ops_each_change_the_layout() {
        let tests: serde_json::Value =
            serde_json::from_str(&read_fixture("workspace_operations/panel_ops.json")).unwrap();
        let mut ops_seen = 0;
        for tc in tests.as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let setup = read_fixture(&format!("expected/{}", tc["setup"].as_str().unwrap()));
            let mut layout = test_json_to_workspace(setup.trim());
            for (i, op) in tc["ops"].as_array().unwrap().iter().enumerate() {
                let before = workspace_to_test_json(&layout);
                apply_workspace_op(&mut layout, op);
                assert_ne!(workspace_to_test_json(&layout), before,
                           "{name}: op {i} ({}) left the layout unchanged", op["op"]);
                ops_seen += 1;
            }
        }
        assert!(ops_seen >= 20, "the panel corpus replayed only {ops_seen} ops");
    }

    #[test]
    fn workspace_pane_ops() {
        run_workspace_operation_fixture("workspace_operations/pane_ops.json");
    }

    /// `OpWorld` trait-level pin for the LAYOUT world (OP_LOG.md §2 Fork 5 /
    /// §12). Proves `LayoutOps` is genuinely wired through the trait — applying a
    /// known layout op via the unified `run_ops_test::<LayoutOps>` runner
    /// produces the SAME canonical JSON as the direct `apply_workspace_op` +
    /// `workspace_to_test_json` path. Together with `op_world_document_envelope`,
    /// this shows the SAME runner spans both vocabularies (the Fork-5 point) with
    /// NO layout journal / undo / gate.
    #[test]
    fn op_world_layout_envelope() {
        let mut layout = WorkspaceLayout::default_layout();
        layout.ensure_pane_layout(1200.0, 800.0);
        let op = serde_json::json!({"op": "tile_panes"});

        // Path A: direct apply_workspace_op + serialize.
        let mut layout_a = layout.clone();
        apply_workspace_op(&mut layout_a, &op);
        let direct = workspace_to_test_json(&layout_a);

        // Path B: through the unified OpWorld runner.
        let mut layout_b = layout.clone();
        let via_trait = run_ops_test::<LayoutOps>(&mut layout_b, std::slice::from_ref(&op));

        assert_eq!(direct, via_trait,
            "OpWorld layout envelope diverged from direct apply_workspace_op path");
        assert!(!LayoutOps::verbs().is_empty(),
            "LayoutOps::verbs() must advertise the layout vocabulary");
    }

    // ---------------------------------------------------------------
    // 3d-2 production-route tests (OP_LOG.md §12, Fork 5, Option B)
    //
    // These pin that the PRODUCTION layout-mutation sites route through the
    // SAME runtime `layout_apply` dispatcher the harness corpus replays through,
    // and that the dispatcher never panics on malformed input. `layout_apply`
    // itself is module-level non-gated, but the WHOLE `workspace` / `panels`
    // module tree is `#[cfg(feature = "web")]` at the crate root in this app, so
    // these tests — which touch `AppState` and the panel dispatcher — are
    // web-gated to match (and the `--no-default-features --lib` build, where the
    // layout subsystem is absent, still compiles).
    // ---------------------------------------------------------------

    /// Production-route pin: drive a real production layout path — the Layers
    /// panel hamburger-menu `close_panel` command (`layers_panel::dispatch`),
    /// the same handler the live UI invokes — against a real `AppState`, and
    /// assert (1) it produces the SAME `WorkspaceLayout` (`workspace_to_test_json`)
    /// as feeding the equivalent op straight to the runtime `layout_apply`
    /// dispatcher, proving the production site routes through the one dispatcher;
    /// and (2) the dirty signal still fired — `needs_save()` flips true, which is
    /// the `bump()` the `act` wrapper reads to persist. ZERO behavior change vs
    /// the pre-3d-2 direct `workspace_layout.close_panel(addr)` call.
    #[cfg(feature = "web")]
    #[test]
    fn layout_production_route_close_panel() {
        use crate::workspace::app_state::AppState;
        use crate::workspace::workspace::{WorkspaceLayout, PanelAddr, GroupAddr, DockId};
        use crate::workspace::test_json::workspace_to_test_json;

        // A real AppState with a known, fixture-shaped default layout.
        let mut st = AppState::new();
        st.workspace_layout = WorkspaceLayout::default_layout();
        // Zero the dirty signal so a post-dispatch `needs_save()` proves the
        // production handler's `bump()` (inside `close_panel`) fired.
        st.workspace_layout.mark_saved();
        assert!(!st.workspace_layout.needs_save(),
            "precondition: layout must start clean");

        // The Layers panel address in the default layout (matches the
        // `panel_close_layers` corpus case: dock 0, group 2, panel 0).
        let addr = PanelAddr {
            group: GroupAddr { dock_id: DockId(0), group_idx: 2 },
            panel_idx: 0,
        };

        // Oracle: the same op fed straight to the runtime dispatcher.
        let mut oracle = WorkspaceLayout::default_layout();
        crate::workspace::layout_apply::layout_apply(
            &mut oracle,
            &crate::workspace::layout_apply::op_close_panel(addr),
        );
        let expected = workspace_to_test_json(&oracle);

        // Production path: the panel hamburger-menu dispatcher.
        crate::panels::layers_panel::dispatch("close_panel", addr, &mut st);

        let actual = workspace_to_test_json(&st.workspace_layout);
        assert_eq!(actual, expected,
            "production close_panel path diverged from the runtime layout_apply dispatcher");
        assert!(st.workspace_layout.needs_save(),
            "production close_panel must still bump the dirty signal (needs_save)");
    }

    /// No-panic pin: the runtime `layout_apply` dispatcher MUST tolerate
    /// malformed / garbage ops without panicking — production input is never
    /// trusted (the document `op_apply` discipline). Missing `op`, unknown verb,
    /// wrong-typed params, and missing required `kind` must all SKIP. A
    /// well-formed op on the same layout must still mutate (sanity), confirming
    /// the harness ISN'T masking a no-op dispatcher.
    #[test]
    fn layout_apply_no_panic_on_malformed() {
        use crate::workspace::workspace::WorkspaceLayout;
        use crate::workspace::layout_apply::layout_apply;
        use crate::workspace::test_json::workspace_to_test_json;

        let mut layout = WorkspaceLayout::default_layout();
        layout.ensure_pane_layout(1200.0, 800.0);
        let baseline = workspace_to_test_json(&layout);

        // None of these must panic; each is a no-op (skip).
        let malformed = [
            serde_json::json!({}),                                  // no "op"
            serde_json::json!({"op": 42}),                          // "op" not a string
            serde_json::json!({"op": "totally_unknown_verb"}),     // unknown verb
            serde_json::json!({"op": "show_panel"}),               // missing required "kind"
            serde_json::json!({"op": "show_panel", "kind": 7}),    // "kind" wrong type
            serde_json::json!({"op": "hide_pane"}),                // missing required "kind"
            serde_json::json!({"op": "close_panel"}),              // missing dock/group/panel
            serde_json::json!({"op": "set_pane_position", "pane_id": "x"}), // garbage param
            serde_json::json!({"op": "toggle_group_collapsed", "dock_id": -1}), // bad number
            serde_json::json!({"op": "redock", "dock_id": "nope"}),
        ];
        for op in &malformed {
            layout_apply(&mut layout, op); // must not panic
        }

        // Skipped ops with valid-but-unknown targets leave the layout unchanged
        // for the cases that resolve to defaults but hit no element. (close_panel
        // with defaulted 0/0/0 may mutate group 0; show_panel with missing kind
        // skips entirely.) We only assert no panic above; here we additionally
        // confirm a WELL-FORMED op still works on a fresh layout (the dispatcher
        // is live, not inert).
        let mut fresh = WorkspaceLayout::default_layout();
        let before = workspace_to_test_json(&fresh);
        layout_apply(&mut fresh, &serde_json::json!(
            {"op": "toggle_group_collapsed", "dock_id": 0, "group_idx": 0}));
        let after = workspace_to_test_json(&fresh);
        assert_ne!(before, after,
            "a well-formed op must still mutate — dispatcher is live");
        // `baseline` is captured to document the malformed loop ran against a
        // real, paned layout; reference it so the binding is not dead.
        assert!(!baseline.is_empty());
    }

    // ---------------------------------------------------------------
    // Pane geometry algorithm test vectors
    // ---------------------------------------------------------------

    use crate::workspace::pane::{Pane, PaneConfig, EdgeSide};

    fn parse_edge_side(s: &str) -> EdgeSide {
        match s {
            "right" => EdgeSide::Right,
            "top" => EdgeSide::Top,
            "bottom" => EdgeSide::Bottom,
            _ => EdgeSide::Left,
        }
    }

    #[test]
    fn algorithm_pane_geometry_vectors() {
        use crate::workspace::pane::PaneLayout;

        let json_str = read_fixture("algorithms/pane_geometry.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

        for tc in tests.as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let func = tc["function"].as_str().unwrap();
            let args = &tc["args"];
            let expected = tc["expected"].as_f64().unwrap();

            let actual = match func {
                "pane_edge_coord" => {
                    let pane = Pane {
                        id: PaneId(0),
                        kind: PaneKind::Canvas,
                        config: PaneConfig::default(),
                        x: args["x"].as_f64().unwrap(),
                        y: args["y"].as_f64().unwrap(),
                        width: args["width"].as_f64().unwrap(),
                        height: args["height"].as_f64().unwrap(),
                    };
                    let edge = parse_edge_side(args["edge"].as_str().unwrap());
                    PaneLayout::pane_edge_coord(&pane, edge)
                }
                _ => panic!("Unknown function: {}", func),
            };

            assert!((actual - expected).abs() < 0.0001,
                "Pane geometry '{}' failed: expected {}, got {}", name, expected, actual);
        }
    }

    // ---------------------------------------------------------------
    // Panel widget-layout (Path B) algorithm test vectors
    // ---------------------------------------------------------------

    #[test]
    fn algorithm_panel_layout_vectors() {
        use crate::interpreter::panel_layout::layout_panel;

        let json_str = read_fixture("algorithms/panel_layout.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();
        let panels = &bundle["panels"];

        for tc in tests.as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let func = tc["function"].as_str().unwrap();
            assert_eq!(func, "layout_panel", "Unknown function: {}", func);
            let panel_id = tc["args"]["panel"].as_str().unwrap();
            let avail_w = tc["args"]["avail_w"].as_i64().unwrap();
            let avail_h = tc["args"]["avail_h"].as_i64().unwrap_or(0);
            // ctx is a JSON object data scope (foreach sources + text bindings);
            // serde_json::Value IS what the expr evaluator consumes, so the
            // fixture ctx passes straight through. Default to empty (literals).
            let empty = serde_json::json!({});
            let ctx = tc["args"].get("ctx").unwrap_or(&empty);
            let expected = &tc["expected"];

            let actual = layout_panel(&panels[panel_id], avail_w, avail_h, ctx);
            assert_eq!(&actual, expected, "Panel layout '{}' mismatch", name);
        }
    }

    /// Layout PANES (the toolbar) through the same pass, from their own golden:
    /// `pane_layout.json` (PATH_B_DESIGN B.7; the toolbar's tool grid is a 2-D
    /// grid). A pane is the layout child with that `id` and a `content`.
    #[test]
    fn algorithm_pane_layout_vectors() {
        use crate::interpreter::panel_layout::layout_panel;

        let json_str = read_fixture("algorithms/pane_layout.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();
        let panes = bundle["layout"]["children"].as_array().unwrap();
        let cases = tests.as_array().unwrap();
        assert!(!cases.is_empty(), "pane_layout.json has no vectors");

        for tc in cases {
            let name = tc["name"].as_str().unwrap();
            assert_eq!(tc["function"].as_str(), Some("layout_panel"), "{name}");
            let pane_id = tc["args"]["pane"].as_str().unwrap();
            let pane = panes
                .iter()
                .find(|c| c["id"].as_str() == Some(pane_id) && c.get("content").is_some())
                .unwrap_or_else(|| panic!("no layout pane '{pane_id}' with content"));
            let avail_w = tc["args"]["avail_w"].as_i64().unwrap();
            let avail_h = tc["args"]["avail_h"].as_i64().unwrap_or(0);
            let empty = serde_json::json!({});
            let ctx = tc["args"].get("ctx").unwrap_or(&empty);
            let actual = layout_panel(pane, avail_w, avail_h, ctx);
            assert_eq!(&actual, &tc["expected"], "Pane layout '{}' mismatch", name);
        }
    }

    /// Layout DIALOGS through the same pass, from their own golden:
    /// `dialog_layout.json` (STATUS-flask 705; #806's review). A case names a
    /// dialog, whose `content` is planned at the dialog's declared width, the
    /// width every shell plans it at.
    #[test]
    fn algorithm_dialog_layout_vectors() {
        use crate::interpreter::panel_layout::layout_panel;

        let json_str = read_fixture("algorithms/dialog_layout.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();
        let cases = tests.as_array().unwrap();
        assert!(!cases.is_empty(), "dialog_layout.json has no vectors");

        for tc in cases {
            let name = tc["name"].as_str().unwrap();
            assert_eq!(tc["function"].as_str(), Some("layout_panel"), "{name}");
            let dialog_id = tc["args"]["dialog"].as_str().unwrap();
            let content = &bundle["dialogs"][dialog_id]["content"];
            assert!(content.is_object(), "no dialog '{dialog_id}' with content");
            let avail_w = tc["args"]["avail_w"].as_i64().unwrap();
            let avail_h = tc["args"]["avail_h"].as_i64().unwrap_or(0);
            let empty = serde_json::json!({});
            let ctx = tc["args"].get("ctx").unwrap_or(&empty);
            let actual = layout_panel(&serde_json::json!({"content": content}), avail_w, avail_h, ctx);
            assert_eq!(&actual, &tc["expected"], "Dialog layout '{}' mismatch", name);
        }
    }

    // ---------------------------------------------------------------
    // Panel widget-TREE (structural snapshot) algorithm test vectors
    // ---------------------------------------------------------------

    /// The INITIAL STATE MAP: the map the web app starts from (no document, no
    /// override), against the reference's spec defaults over EVERY `state:`
    /// variable (`initial_state_map.json`). Names every variable that differs.
    /// The web app's `AppState` exists only with the `web` feature; the engine's
    /// twin is `ffi.rs`'s `the_engine_starts_from_the_spec_defaults_...`.
    #[cfg(feature = "web")]
    #[test]
    fn algorithm_initial_state_map() {
        let json_str = read_fixture("algorithms/initial_state_map.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        let expected = tests[0]["expected"].as_object().unwrap();
        assert!(expected.len() > 100, "the golden carries every state variable: {}", expected.len());
        let st = crate::workspace::app_state::AppState::new();
        let live = crate::workspace::dock_panel::build_live_state_map(&st);
        let diffs: Vec<String> = expected.iter()
            .filter(|(k, v)| live.get(*k) != Some(*v))
            .map(|(k, v)| format!("{k}: spec {v} vs app {}", live.get(k).map_or("ABSENT".into(), |x| x.to_string())))
            .collect();
        assert!(diffs.is_empty(), "{} of {} differ:\n{}", diffs.len(), expected.len(), diffs.join("\n"));
    }

    #[test]
    fn algorithm_widget_tree_vectors() {
        use crate::interpreter::widget_tree::widget_tree;

        let json_str = read_fixture("algorithms/panel_widget_tree.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();
        let panels = &bundle["panels"];

        for tc in tests.as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let func = tc["function"].as_str().unwrap();
            assert_eq!(func, "widget_tree", "Unknown function: {}", func);
            let panel_id = tc["args"]["panel"].as_str().unwrap();
            // ctx is a JSON object data scope (foreach sources only); it passes
            // straight to the expr evaluator. Default to empty (literals-only).
            let empty = serde_json::json!({});
            let ctx = tc["args"].get("ctx").unwrap_or(&empty);
            let expected = &tc["expected"];

            let actual = widget_tree(&panels[panel_id], ctx);
            assert_eq!(&actual, expected, "Panel widget tree '{}' mismatch", name);
        }
    }

    /// Every DIALOG through the same widget-tree pass, from its own golden
    /// (`dialog_widget_tree.json`, generated from the bundle's whole dialog set).
    #[test]
    fn algorithm_dialog_widget_tree_vectors() {
        use crate::interpreter::widget_tree::widget_tree;

        let json_str = read_fixture("algorithms/dialog_widget_tree.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();
        let dialogs = bundle["dialogs"].as_object().unwrap();
        let cases = tests.as_array().unwrap();
        assert_eq!(cases.len(), dialogs.len(), "one vector per dialog in the bundle");

        let mut failed = vec![];
        for tc in cases {
            let name = tc["name"].as_str().unwrap();
            assert_eq!(tc["function"].as_str(), Some("widget_tree"), "{name}");
            let dialog_id = tc["args"]["dialog"].as_str().unwrap();
            let empty = serde_json::json!({});
            let ctx = tc["args"].get("ctx").unwrap_or(&empty);
            if widget_tree(&dialogs[dialog_id], ctx) != tc["expected"] {
                failed.push(name.to_string());
            }
        }
        assert!(failed.is_empty(), "dialog widget trees mismatch: {failed:?}");
    }

    // ---------------------------------------------------------------
    // Panel bind-VALUE (resolved snapshot) algorithm test vectors
    // ---------------------------------------------------------------

    #[test]
    fn algorithm_bind_values_vectors() {
        use crate::interpreter::bind_values::bind_values;

        let json_str = read_fixture("algorithms/panel_bind_values.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();
        let panels = &bundle["panels"];

        for tc in tests.as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let func = tc["function"].as_str().unwrap();
            assert_eq!(func, "bind_values", "Unknown function: {}", func);
            // A case names a compiled panel (`panel`) or a dialog (`dialog`).
            let subject = match tc["args"]["dialog"].as_str() {
                Some(dialog_id) => &bundle["dialogs"][dialog_id],
                None => &panels[tc["args"]["panel"].as_str().unwrap()],
            };
            assert!(subject.is_object(), "Panel bind values '{}': no such subject", name);
            // ctx is a JSON object data scope (state / panel / data namespaces);
            // it passes straight to the expr evaluator, as in the two sibling
            // panel passes. Default to empty (everything resolves to null).
            let empty = serde_json::json!({});
            let ctx = tc["args"].get("ctx").unwrap_or(&empty);
            let expected = &tc["expected"];

            let actual = bind_values(subject, ctx);
            assert_eq!(&actual, expected, "Panel bind values '{}' mismatch", name);
        }
    }

    /// Whether a dropdown action item is already in force (WIDGET_EVENTS.md,
    /// "Showing an item's check"), from the shared corpus Swift also drives.
    #[test]
    fn algorithm_dropdown_action_in_force_vectors() {
        use crate::interpreter::widget_commit::action_in_force;
        let json_str = read_fixture("algorithms/dropdown_action_in_force.json");
        let doc: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();
        let vectors = doc["vectors"].as_array().unwrap();
        let mut seen = std::collections::HashSet::new();
        for tc in vectors {
            let name = tc["name"].as_str().unwrap();
            let actions = match tc["actions"].as_str().unwrap() {
                "fixture" => &doc["actions"],
                "workspace" => &bundle["actions"],
                other => panic!("{name}: unknown actions source {other}"),
            };
            let got = action_in_force(&tc["item"], tc["panel_id"].as_str().unwrap(), actions, &tc["scope"]);
            assert_eq!(got, tc["expected"], "dropdown action in force '{name}'");
            seen.insert(got.to_string());
        }
        // Every one of the three answers is exercised, or an arm is vacuous.
        assert_eq!(seen.len(), 3, "answers exercised: {seen:?}");
    }

    /// The census 5.8 claim, in this port: two data scopes differing only in
    /// `panel.hex` — "664040" vs "664141", the colour divergence's byte pattern
    /// — are INDISTINGUISHABLE to `widget_tree` (key names only) and to
    /// `layout_panel` (scalar count times a constant), and differ in exactly one
    /// `bind_values` row. That difference is the reason this family exists, so
    /// it is asserted here rather than only in the shared corpus.
    #[test]
    fn bind_values_separates_equal_length_hex_where_the_older_gates_cannot() {
        use crate::interpreter::bind_values::bind_values;
        use crate::interpreter::panel_layout::layout_panel;
        use crate::interpreter::widget_tree::widget_tree;

        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();
        let panel = &bundle["panels"]["color_panel_content"];

        let ctx_of = |hex: &str| {
            serde_json::json!({
                "state": {"fill_color": "#664040", "fill_on_top": true},
                "panel": {"mode": "hsb", "hex": hex},
            })
        };
        let (a, b) = (ctx_of("664040"), ctx_of("664141"));

        assert_eq!(widget_tree(panel, &a), widget_tree(panel, &b),
            "widget_tree is expected to be blind to bind VALUES");
        assert_eq!(layout_panel(panel, 228, 600, &a), layout_panel(panel, 228, 600, &b),
            "layout_panel is expected to be blind to equal-length text");

        let rows_a = bind_values(panel, &a);
        let rows_b = bind_values(panel, &b);
        let ra = rows_a.as_array().unwrap();
        let rb = rows_b.as_array().unwrap();
        assert_eq!(ra.len(), rb.len());
        let diff: Vec<_> = ra.iter().zip(rb.iter()).filter(|(x, y)| x != y).collect();
        assert_eq!(diff.len(), 1, "expected exactly one differing row, got {:?}", diff);
        let (x, y) = diff[0];
        assert_eq!(x["id"], "cp_hex");
        assert_eq!(x["key"], "bind.value");
        assert_eq!(x["value"], "664040");
        assert_eq!(y["value"], "664141");
    }

    // ---------------------------------------------------------------
    // Menu enabled/checked (chrome seam) algorithm test vectors
    // ---------------------------------------------------------------

    #[test]
    fn algorithm_menu_state_vectors() {
        use crate::interpreter::menu_state::menu_state;

        let json_str = read_fixture("algorithms/menu_state.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();
        let menubar = &bundle["menubar"];

        for tc in tests.as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let func = tc["function"].as_str().unwrap();
            assert_eq!(func, "menu_state", "Unknown function: {}", func);
            // ctx is a JSON object data scope (state / active_document / workspace
            // / panels / panes namespaces); it passes straight to the expr
            // evaluator as the per-item enabled_when/checked_when context.
            let ctx = &tc["args"]["ctx"];
            let expected = &tc["expected"];

            let actual = menu_state(menubar, ctx);
            assert_eq!(&actual, expected, "Menu state '{}' mismatch", name);
        }
    }

    /// The two DYNAMIC submenus (`menu_workspace`, `menu_appearance`): the
    /// entries each lists, which `menu_state.json` cannot see. Generated from
    /// the reference by scripts/gen_submenu_entries_corpus.py.
    #[test]
    fn algorithm_submenu_entries_vectors() {
        use crate::interpreter::menu_state::{appearance_entries, workspace_entries};

        let tests: serde_json::Value =
            serde_json::from_str(&read_fixture("algorithms/submenu_entries.json")).unwrap();
        let cases = tests.as_array().unwrap();
        assert!(cases.len() >= 9, "the corpus has {} cases", cases.len());
        for tc in cases {
            let name = tc["name"].as_str().unwrap();
            let args = &tc["args"];
            let strings = |v: &serde_json::Value| -> Vec<String> {
                v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
            };
            let actual = match tc["function"].as_str().unwrap() {
                "workspace_entries" => workspace_entries(&strings(&args["saved"]), args["active"].as_str().unwrap()),
                "appearance_entries" => {
                    let apps: Vec<(String, String)> = args["appearances"].as_array().unwrap().iter()
                        .map(|a| (a["name"].as_str().unwrap().to_string(), a["label"].as_str().unwrap().to_string()))
                        .collect();
                    appearance_entries(&apps, args["active"].as_str())
                }
                other => panic!("Unknown function: {other}"),
            };
            assert_eq!(&actual, &tc["expected"], "submenu entries '{name}' mismatch");
        }
    }

    /// The PANEL-menu arm of the same chrome seam.
    ///
    /// `menu_state.json` pins the MENUBAR; nothing pinned a panel hamburger
    /// menu's dynamic state, and the gap was not academic. Until this landed
    /// this port answered every panel-menu `checked_when` with a hard-coded
    /// `false` (fourteen per-panel `is_checked` hooks, one of them a
    /// `return false` whose comment claimed the generic evaluator resolved
    /// them) while JasSwift answered five of the Brushes panel's with a
    /// hand-coded native rule — the same predicate, two answers.
    ///
    /// The subject is the SAME `menu_state` walk, applied to a panel's `menu:`
    /// array wrapped as one menu, so paths read `[0, i]`.
    #[test]
    fn algorithm_panel_menu_state_vectors() {
        use crate::interpreter::menu_state::menu_state;

        let json_str = read_fixture("algorithms/panel_menu_state.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();

        let cases = tests.as_array().unwrap();
        assert!(cases.len() >= 6, "corpus shrank: {} cases", cases.len());
        let mut checked_rows = 0usize;
        for tc in cases {
            let name = tc["name"].as_str().unwrap();
            let func = tc["function"].as_str().unwrap();
            assert_eq!(func, "panel_menu_state", "Unknown function: {}", func);
            let pid = tc["args"]["panel"].as_str().unwrap();
            let menu = bundle["panels"][pid]["menu"].clone();
            assert!(menu.is_array(), "panel {} has no menu in the bundle", pid);
            let menubar = serde_json::json!([{ "items": menu }]);
            let ctx = &tc["args"]["ctx"];

            let actual = menu_state(&menubar, ctx);
            assert_eq!(&actual, &tc["expected"], "Panel menu state '{}' mismatch", name);
            checked_rows += tc["expected"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["checked"].is_boolean())
                .count();
        }
        // Anti-vacuity: a runner over rows that carry no predicate passes
        // without evaluating anything.
        assert!(checked_rows >= 29, "only {checked_rows} checked rows evaluated");
    }

    /// The panel-state WRITE arm of the same chrome seam.
    ///
    /// `panel_menu_state.json` seeds a panel scope directly and pins how the
    /// check marks are DERIVED from it. It says nothing about how the scope
    /// comes to hold the user's choices, and that is where the two active ports
    /// diverged next: this port stored no Brushes panel state at all, so every
    /// Brushes check mark evaluated the declared default forever while
    /// JasSwift's shared panel store moved with the user.
    ///
    /// The subject is the round trip — declared defaults, the generic
    /// `set_panel_state` effect, the scope read back, the panel's own menu
    /// evaluated against it — driven through THIS port's storage
    /// (`apply_set_panel_state_with_ctx` writing, `panel_menu_ctx` reading). A
    /// port that stores nothing returns the defaults and reds on the first case.
    #[cfg(feature = "web")]
    #[test]
    fn algorithm_panel_state_write_vectors() {
        use crate::interpreter::menu_state::menu_state;
        use crate::workspace::app_state::AppState;

        let json_str = read_fixture("algorithms/panel_state_writes.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

        let bundle_str =
            std::fs::read_to_string(format!("{}/../workspace/workspace.json", FIXTURES)).unwrap();
        let bundle: serde_json::Value = serde_json::from_str(&bundle_str).unwrap();

        let cases = tests.as_array().unwrap();
        assert!(cases.len() >= 8, "corpus shrank: {} cases", cases.len());
        let mut checked_rows = 0usize;
        let mut panels_seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for tc in cases {
            let name = tc["name"].as_str().unwrap();
            let func = tc["function"].as_str().unwrap();
            assert_eq!(func, "panel_state_writes", "Unknown function: {}", func);
            let pid = tc["args"]["panel"].as_str().unwrap();
            panels_seen.insert(pid);
            let writes = tc["args"]["writes"].as_array().unwrap();
            assert!(!writes.is_empty(), "case '{}' performs no write", name);

            // This port's storage, driven exactly as an action's effect drives
            // it: a fresh AppState seeded only by the bundle's declared
            // defaults, then one generic set_panel_state per write.
            let mut st = AppState::new();
            for w in writes {
                let mut sps = serde_json::Map::new();
                // `write_as` is the YAML's SHORT spelling of the panel; the
                // scope is read back by the content id. The write must
                // normalise (`panel_content_id`) or the case reds.
                let write_as = tc["args"]["write_as"].as_str().unwrap_or(pid);
                sps.insert("panel".to_string(), serde_json::Value::String(write_as.to_string()));
                sps.insert("key".to_string(), w["key"].clone());
                sps.insert("value".to_string(), w["value"].clone());
                crate::interpreter::renderer::apply_set_panel_state_with_ctx(&sps, &mut st, None);
            }
            // The scope this port would evaluate the panel's menu against.
            let scope = crate::panels::panel_menu::panel_menu_ctx(pid, &st)["panel"].clone();
            assert_eq!(
                &scope, &tc["expected"]["panel_state"],
                "Panel scope after the writes of '{}' mismatch", name
            );

            let menu = bundle["panels"][pid]["menu"].clone();
            assert!(menu.is_array(), "panel {} has no menu in the bundle", pid);
            let menubar = serde_json::json!([{ "items": menu }]);
            let ctx = serde_json::json!({
                "panel": scope,
                "preferences": tc["args"]["preferences"],
            });
            let actual = menu_state(&menubar, &ctx);
            assert_eq!(&actual, &tc["expected"]["menu"], "Panel menu after '{}' mismatch", name);
            checked_rows += tc["expected"]["menu"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["checked"].is_boolean())
                .count();
        }
        // Anti-vacuity: rows with no predicate pass without evaluating anything,
        // and a corpus naming one panel is satisfied by a Brushes-shaped hook.
        assert!(checked_rows >= 70, "only {checked_rows} checked rows evaluated");
        assert!(panels_seen.len() >= 2, "only one panel covered");
    }

    /// The derivation `layout -> panels.<id>` that `menu_state` takes as
    /// GIVEN. menu_state.json feeds the panels map in as input, so nothing
    /// watched how that map is computed from a dock layout — the seam where
    /// a panel can be a group MEMBER while being off screen (a background
    /// tab, a collapsed group/dock, a hidden dock pane). These vectors pin
    /// the predicate itself: on screen iff it is its group's active tab and
    /// every container above it is expanded and shown.
    #[test]
    fn algorithm_panel_on_screen_vectors() {
        use crate::workspace::layout_apply::panel_kind_str;
        use crate::workspace::workspace::{PanelKind, WorkspaceLayout};
        #[allow(unused_imports)]
        use crate::workspace::test_json;

        let json_str = read_fixture("algorithms/panel_on_screen.json");
        let tests: serde_json::Value = serde_json::from_str(&json_str).unwrap();

        const ALL16: &[PanelKind] = &[
            PanelKind::Layers,
            PanelKind::Color,
            PanelKind::Swatches,
            PanelKind::Brushes,
            PanelKind::Gradient,
            PanelKind::Stroke,
            PanelKind::Properties,
            PanelKind::Character,
            PanelKind::Paragraph,
            PanelKind::Artboards,
            PanelKind::Align,
            PanelKind::Boolean,
            PanelKind::Opacity,
            PanelKind::MagicWand,
            PanelKind::Symbols,
            PanelKind::Concepts,
        ];

        let cases = tests.as_array().unwrap();
        assert!(!cases.is_empty(), "panel_on_screen corpus is empty");
        for tc in cases {
            let name = tc["name"].as_str().unwrap();
            let func = tc["function"].as_str().unwrap();
            assert_eq!(func, "panel_on_screen", "Unknown function: {}", func);
            let layout: WorkspaceLayout = crate::workspace::test_json::test_json_to_workspace(
                &tc["args"]["layout"].to_string(),
            );
            let expected = tc["expected"].as_object().unwrap();
            assert_eq!(expected.len(), ALL16.len(), "'{}' must name every kind", name);
            for &kind in ALL16 {
                let id = panel_kind_str(kind);
                let want = expected[id].as_bool().unwrap();
                assert_eq!(
                    layout.panel_on_screen(kind),
                    want,
                    "'{}': panel_on_screen({}) should be {}",
                    name,
                    id,
                    want
                );
            }
        }
    }

    /// A tile's selection outline (`bind.selected_in`), scoped by its
    /// `select`'s library. Expected values come from the RULE, applied by the
    /// corpus's generator, not from either port. Swift runs the same file.
    #[test]
    fn algorithm_tile_selected_in_vectors() {
        let json_str = read_fixture("algorithms/tile_selected_in.json");
        let doc: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        let cases = doc["cases"].as_array().unwrap();
        // Anti-vacuity: both answers, and the case the scope law exists for.
        let trues = cases.iter().filter(|c| c["expected"] == true).count();
        assert!(trues >= 3 && cases.len() - trues >= 3, "{trues} true of {}", cases.len());
        assert!(cases.iter().any(|c| c["name"] == "swatch_same_index_in_another_library_is_not_selected"));
        let mut failures = Vec::new();
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let want = c["expected"].as_bool().unwrap();
            let got = crate::interpreter::tile_selection::selected_in(&c["element"], &c["context"]);
            if got != want {
                failures.push(format!("{name}: got {got}, want {want}"));
            }
        }
        assert!(failures.is_empty(), "{} of {} cases wrong:\n{}", failures.len(), cases.len(), failures.join("\n"));
    }

    /// When a colour swatch is a button and when Tab stops on it (row 752).
    /// The cases are written from the spec; the reference and Swift run the
    /// same file.
    #[test]
    fn algorithm_swatch_press_vectors() {
        use crate::interpreter::swatch_press::{is_button, is_stop};
        let doc: serde_json::Value = serde_json::from_str(&read_fixture("algorithms/swatch_press.json")).unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert!(cases.len() >= 10, "{} cases", cases.len());
        let failures: Vec<String> = cases
            .iter()
            .filter_map(|c| {
                let want = (c["button"].as_bool().unwrap(), c["stop"].as_bool().unwrap());
                let got = (is_button(&c["node"]), is_stop(&c["node"], &c["scope"]));
                (got != want).then(|| format!("{}: got {got:?}, want {want:?}", c["name"]))
            })
            .collect();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Laying a user's saved libraries over the bundle's (the Mac's launch
    /// merge; the engine's for the Windows shell). Each case's files go into
    /// an empty directory and the engine's loader reads it. Expected values
    /// come from the RULE (the corpus's generator). Swift runs the same file.
    #[test]
    fn algorithm_user_library_merge_vectors() {
        use crate::interpreter::user_libraries::{load_user_libraries, merged_libraries, USER_LIBRARY_KINDS};
        let doc: serde_json::Value =
            serde_json::from_str(&read_fixture("algorithms/user_library_merge.json")).unwrap();
        let bundle = &doc["bundle"];
        let cases = doc["cases"].as_array().unwrap();
        let unchanged = |c: &serde_json::Value| USER_LIBRARY_KINDS.iter().all(|(k, _)| c["expected"][*k] == bundle[*k]);
        let kept = cases.iter().filter(|c| unchanged(c)).count();
        assert!(kept >= 3 && cases.len() - kept >= 3, "{kept} of {} cases keep the bundle", cases.len());
        let base = std::env::temp_dir().join(format!("jas-user-libs-{}", std::process::id()));
        let mut failures = Vec::new();
        for (i, c) in cases.iter().enumerate() {
            let name = c["name"].as_str().unwrap();
            let root = base.join(format!("{i:02}"));
            std::fs::create_dir_all(&root).unwrap();
            for (rel, text) in c["files"].as_object().unwrap() {
                let path = root.join(rel);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, text.as_str().unwrap()).unwrap();
            }
            let user = load_user_libraries(&root);
            for (kind, _) in USER_LIBRARY_KINDS {
                let got = merged_libraries(&bundle[kind], &user[kind]);
                if got != c["expected"][kind] {
                    failures.push(format!("{name} [{kind}]: got {got}, want {}", c["expected"][kind]));
                }
            }
        }
        let _ = std::fs::remove_dir_all(&base);
        assert!(failures.is_empty(), "{} wrong:\n{}", failures.len(), failures.join("\n"));
    }

    /// FLOATSPELL: the one spelling of a full-precision f64. Expected values
    /// come from the RULE (computed in Python), not from either port, so this
    /// binds Rust as tightly as it binds Swift.
    #[test]
    fn algorithm_float_format_vectors() {
        let json_str = read_fixture("algorithms/float_format.json");
        let doc: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert!(!cases.is_empty(), "float_format corpus is empty");
        let mut exponent_cases = 0;
        for c in cases {
            let v = c["value"].as_f64().unwrap();
            let want = c["expected"].as_str().unwrap();
            let got = crate::geometry::svg::fmt_full(v);
            assert_eq!(got, want, "fmt_full({v:?})");
            // Round-trip: the whole point of "shortest that round-trips".
            assert_eq!(
                got.parse::<f64>().unwrap().to_bits(),
                v.to_bits(),
                "fmt_full({v:?}) = {got} does not read back as the same f64"
            );
            if format!("{v:?}").contains('e') {
                exponent_cases += 1;
            }
            assert!(
                !got.contains('e') && !got.contains('E'),
                "fixed notation only, got {got}"
            );
        }
        // ANTI-VACUITY: the corpus must actually contain the cases where the
        // two ports diverge, or it proves nothing about the hazard it exists
        // for.
        assert!(
            exponent_cases >= 6,
            "corpus must carry exponent-boundary values; found {exponent_cases}"
        );
    }

    /// Law: every JSON number in a shared corpus, document, or FFI call lands
    /// on the same nearest IEEE-754 f64 in every port (matching Python's `json`
    /// and Swift's `JSONSerialization`).
    /// Defect: `serde_json`'s default float parser is not correctly rounded —
    /// e.g. `240.15748031496062` reads as `240.15748031496065`, the next f64
    /// up.
    /// Cure: enable `serde_json`'s `float_roundtrip` feature in `Cargo.toml`.
    #[test]
    fn json_reader_reads_the_nearest_f64() {
        let literals = [
            "240.15748031496062",
            "240.15748031496065",
            "253.84076828674802",
            "959.7451819098103",
            "-451.37681906657724",
            "-193.97951526816757",
            "949.6649046639513",
        ];
        let json = format!("[{}]", literals.join(", "));
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let arr = parsed.as_array().unwrap();
        assert_eq!(
            arr.len(),
            7,
            "expected 7 parsed JSON numbers, got {}",
            arr.len()
        );
        // Control: the first two literals are adjacent f64s, so a reader that
        // collapses the pair cannot pass.
        let first_expected: f64 = literals[0].parse().unwrap();
        let second_expected: f64 = literals[1].parse().unwrap();
        assert_ne!(
            first_expected.to_bits(),
            second_expected.to_bits(),
            "control failed: {} and {} must parse to distinct f64s",
            literals[0],
            literals[1]
        );
        for (lit, val) in literals.iter().zip(arr.iter()) {
            let expected: f64 = lit.parse().unwrap();
            let got = val.as_f64().unwrap();
            assert_eq!(
                got.to_bits(),
                expected.to_bits(),
                "serde_json read literal {lit} as {got:?} instead of {expected:?} \
                 (enable serde_json's float_roundtrip feature)"
            );
        }
    }

    // ---------------------------------------------------------------
    // Toolbar and menu structure tests
    // ---------------------------------------------------------------

    // ---------------------------------------------------------------
    // STROKEWIDTH: the field-scoped Stroke-panel apply law
    // ---------------------------------------------------------------
    //
    // Runs test_fixtures/stroke_apply/panel_edit.json — the shared corpus
    // that pins this law across the three LIVE implementations (the
    // workspace_interpreter reference, this port, and Swift). The
    // reference states the field -> attribute-group table
    // (workspace_interpreter/stroke_law.py); `StrokeEditGroup` mirrors it.
    // A vector's `expected` is a DELTA over its effective base: the keys
    // it names are what the edit changed, and every key it omits must come
    // back unchanged.

    /// A fixture colour: 6-char hex, or the `{space, components, a}` object
    /// form. The object form exists because a stroke colour is NOT hex —
    /// hex flattens the space, drops the alpha and quantises to 8 bits, and
    /// a panel edit must hand the colour back bit-for-bit.
    fn color_from_attrs(spec: &serde_json::Value)
        -> crate::geometry::element::Color
    {
        use crate::geometry::element::Color;
        if let Some(hex) = spec.as_str() {
            return Color::from_hex(hex).expect("fixture colour must parse");
        }
        let f = |k: &str| spec.get(k).and_then(|v| v.as_f64())
            .unwrap_or_else(|| panic!("fixture colour missing '{}'", k));
        let a = spec.get("a").and_then(|v| v.as_f64()).unwrap_or(1.0);
        match spec.get("space").and_then(|v| v.as_str()) {
            Some("cmyk") => Color::Cmyk {
                c: f("c"), m: f("m"), y: f("y"), k: f("k"), a },
            Some("hsb") => Color::Hsb { h: f("h"), s: f("s"), b: f("b"), a },
            Some("rgb") => Color::Rgb { r: f("r"), g: f("g"), b: f("b"), a },
            other => panic!("unknown fixture colour space {:?}", other),
        }
    }

    /// The Stroke a fixture attribute map describes, taking anything it
    /// omits from `base`.
    fn stroke_from_attrs(base: &crate::geometry::element::Stroke,
                         attrs: &serde_json::Value)
        -> crate::geometry::element::Stroke
    {
        use crate::geometry::element::{
            Arrowhead, ArrowAlign, LineCap, LineJoin, StrokeAlign,
        };
        let mut s = *base;
        if let Some(v) = attrs.get("color") {
            if !v.is_null() { s.color = color_from_attrs(v); }
        }
        if let Some(v) = attrs.get("width").and_then(|v| v.as_f64()) { s.width = v; }
        if let Some(v) = attrs.get("linecap").and_then(|v| v.as_str()) {
            s.linecap = match v {
                "round" => LineCap::Round,
                "square" => LineCap::Square,
                _ => LineCap::Butt,
            };
        }
        if let Some(v) = attrs.get("linejoin").and_then(|v| v.as_str()) {
            s.linejoin = match v {
                "round" => LineJoin::Round,
                "bevel" => LineJoin::Bevel,
                _ => LineJoin::Miter,
            };
        }
        if let Some(v) = attrs.get("miter_limit").and_then(|v| v.as_f64()) {
            s.miter_limit = v;
        }
        if let Some(v) = attrs.get("align").and_then(|v| v.as_str()) {
            s.align = match v {
                "inside" => StrokeAlign::Inside,
                "outside" => StrokeAlign::Outside,
                _ => StrokeAlign::Center,
            };
        }
        if let Some(v) = attrs.get("dash").and_then(|v| v.as_array()) {
            s.dash_pattern = [0.0; 6];
            s.dash_len = v.len() as u8;
            for (i, d) in v.iter().enumerate() {
                s.dash_pattern[i] = d.as_f64().unwrap();
            }
        }
        if let Some(v) = attrs.get("dash_align_anchors").and_then(|v| v.as_bool()) {
            s.dash_align_anchors = v;
        }
        if let Some(v) = attrs.get("start_arrow").and_then(|v| v.as_str()) {
            s.start_arrow = Arrowhead::from_str(v);
        }
        if let Some(v) = attrs.get("end_arrow").and_then(|v| v.as_str()) {
            s.end_arrow = Arrowhead::from_str(v);
        }
        if let Some(v) = attrs.get("start_arrow_scale").and_then(|v| v.as_f64()) {
            s.start_arrow_scale = v;
        }
        if let Some(v) = attrs.get("end_arrow_scale").and_then(|v| v.as_f64()) {
            s.end_arrow_scale = v;
        }
        if let Some(v) = attrs.get("arrow_align").and_then(|v| v.as_str()) {
            s.arrow_align = if v == "center_at_end" {
                ArrowAlign::CenterAtEnd
            } else {
                ArrowAlign::TipAtEnd
            };
        }
        if let Some(v) = attrs.get("opacity").and_then(|v| v.as_f64()) {
            s.opacity = v;
        }
        s
    }

    #[cfg(feature = "web")]
    /// The StrokePanelState a fixture panel map describes (its defaults
    /// block plus the vector's overrides).
    fn stroke_panel_from_attrs(attrs: &serde_json::Value)
        -> crate::workspace::app_state::StrokePanelState
    {
        let mut sp = crate::workspace::app_state::StrokePanelState::default();
        let s = |k: &str| attrs.get(k).and_then(|v| v.as_str()).map(|v| v.to_string());
        let f = |k: &str| attrs.get(k).and_then(|v| v.as_f64());
        let b = |k: &str| attrs.get(k).and_then(|v| v.as_bool());
        if let Some(v) = s("cap") { sp.cap = v; }
        if let Some(v) = s("join") { sp.join = v; }
        if let Some(v) = f("miter_limit") { sp.miter_limit = v; }
        if let Some(v) = s("align_stroke") { sp.align = v; }
        if let Some(v) = b("dashed") { sp.dashed = v; }
        if let Some(v) = f("dash_1") { sp.dash_1 = v; }
        if let Some(v) = f("gap_1") { sp.gap_1 = v; }
        sp.dash_2 = f("dash_2");
        sp.gap_2 = f("gap_2");
        sp.dash_3 = f("dash_3");
        sp.gap_3 = f("gap_3");
        if let Some(v) = b("dash_align_anchors") { sp.dash_align_anchors = v; }
        if let Some(v) = s("start_arrowhead") { sp.start_arrowhead = v; }
        if let Some(v) = s("end_arrowhead") { sp.end_arrowhead = v; }
        if let Some(v) = f("start_arrowhead_scale") { sp.start_arrowhead_scale = v; }
        if let Some(v) = f("end_arrowhead_scale") { sp.end_arrowhead_scale = v; }
        if let Some(v) = s("arrow_align") { sp.arrow_align = v; }
        if let Some(v) = s("profile") { sp.profile = v; }
        if let Some(v) = b("profile_flipped") { sp.profile_flipped = v; }
        if let Some(v) = f("weight") { sp.weight = v; }
        sp
    }

    /// Merge a JSON object over another, shallow (the vector's overrides
    /// over the corpus defaults / its base).
    fn merged(base: &serde_json::Value, over: &serde_json::Value) -> serde_json::Value {
        let mut out = base.as_object().cloned().unwrap_or_default();
        if let Some(o) = over.as_object() {
            for (k, v) in o { out.insert(k.clone(), v.clone()); }
        }
        serde_json::Value::Object(out)
    }

    // Runs test_fixtures/gradient_stop/stop_edit.json, the shared corpus
    // for the Gradient panel's stop-edit law (GRADIENT.md, STOP_OPACITY_COMBO
    // and STOP_LOCATION_COMBO). The reference (`gradient_law.edit_stop`) and
    // Swift read the same file.
    #[test]
    fn gradient_stop_edit_corpus() {
        use crate::geometry::element::{Color, GradientStop};
        use crate::interpreter::gradient_host::edit_stop;
        fn stop(v: &serde_json::Value) -> GradientStop {
            GradientStop {
                color: Color::from_hex(v["color"].as_str().unwrap()).unwrap(),
                opacity: v["opacity"].as_f64().unwrap(),
                location: v["location"].as_f64().unwrap(),
                midpoint_to_next: v["midpoint_to_next"].as_f64().unwrap(),
            }
        }
        let raw = read_fixture("gradient_stop/stop_edit.json");
        let corpus: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let (mut refused, mut written) = (0usize, 0usize);
        for vec in corpus["vectors"].as_array().unwrap() {
            let name = vec["name"].as_str().unwrap();
            let stops: Vec<GradientStop> = vec["stops"].as_array().unwrap().iter().map(stop).collect();
            let got = edit_stop(&stops, vec["index"].as_i64().unwrap(),
                                vec["field"].as_str().unwrap(), &vec["value"]);
            if vec["expected"].is_null() {
                assert!(got.is_none(), "gradient_stop '{}': must refuse", name);
                refused += 1;
            } else {
                let (out, idx) = got.unwrap_or_else(|| panic!("gradient_stop '{}': refused", name));
                let want: Vec<GradientStop> = vec["expected"]["stops"].as_array().unwrap().iter().map(stop).collect();
                assert_eq!(out, want, "gradient_stop '{}': stops", name);
                assert_eq!(idx as i64, vec["expected"]["index"].as_i64().unwrap(), "gradient_stop '{}': index", name);
                written += 1;
            }
        }
        assert!(refused >= 3 && written >= 5, "corpus too thin: {} refused, {} written", refused, written);
    }

    // Runs test_fixtures/gradient_stop/stop_color.json, the shared corpus for
    // the stop-colour law (row 198). The reference (`gradient_law.set_stop_color`)
    // and Swift read the same file.
    #[test]
    fn gradient_stop_color_corpus() {
        use crate::geometry::element::{Color, GradientStop};
        use crate::interpreter::gradient_host::set_stop_color;
        fn stop(v: &serde_json::Value) -> GradientStop {
            GradientStop {
                color: Color::from_hex(v["color"].as_str().unwrap()).unwrap(),
                opacity: v["opacity"].as_f64().unwrap(),
                location: v["location"].as_f64().unwrap(),
                midpoint_to_next: v["midpoint_to_next"].as_f64().unwrap(),
            }
        }
        let corpus: serde_json::Value = serde_json::from_str(&read_fixture("gradient_stop/stop_color.json")).unwrap();
        let (mut refused, mut written) = (0usize, 0usize);
        for vec in corpus["vectors"].as_array().unwrap() {
            let name = vec["name"].as_str().unwrap();
            let stops: Vec<GradientStop> = vec["stops"].as_array().unwrap().iter().map(stop).collect();
            let got = set_stop_color(&stops, vec["index"].as_i64().unwrap(), &vec["value"]);
            if vec["expected"].is_null() {
                assert!(got.is_none(), "stop_color '{}': must refuse, got {:?}", name, got);
                refused += 1;
            } else {
                let (out, idx) = got.unwrap_or_else(|| panic!("stop_color '{}': refused", name));
                let want: Vec<GradientStop> = vec["expected"]["stops"].as_array().unwrap().iter().map(stop).collect();
                assert_eq!(out, want, "stop_color '{}': stops", name);
                assert_eq!(idx as i64, vec["expected"]["index"].as_i64().unwrap(), "stop_color '{}': index", name);
                written += 1;
            }
        }
        assert!(refused >= 6 && written >= 2, "corpus too thin: {} refused, {} written", refused, written);
    }

    // Row 793: test_fixtures/gradient_stop/menu_rows.json, which rows of the
    // Gradient menu can be pressed: they go by the gradient the panel shows,
    // the selection's. The engine's half is in ffi.rs.
    #[cfg(feature = "web")]
    #[test]
    fn gradient_menu_rows_corpus() {
        use crate::interpreter::gradient_host::GRADIENT_PANEL;
        use crate::workspace::workspace::PanelKind;
        let corpus: serde_json::Value = serde_json::from_str(&read_fixture("gradient_stop/menu_rows.json")).unwrap();
        let rows = ["gradient_reverse", "gradient_distribute_stops", "gradient_reset_midpoints"];
        let vectors = corpus["vectors"].as_array().unwrap();
        assert!(vectors.len() >= 10, "{} vectors", vectors.len());
        for c in vectors {
            let mut st = crate::workspace::app_state::AppState::new();
            if st.tabs.is_empty() {
                st.tabs.push(crate::workspace::app_state::TabState::new());
                st.active_tab = 0;
            }
            let mut doc = crate::geometry::svg::svg_to_document(c["svg"].as_str().unwrap());
            doc.selection = c["select"].as_array().unwrap().iter()
                .map(|i| crate::document::document::ElementSelection::all(vec![0, i.as_u64().unwrap() as usize])).collect();
            st.tabs[0].model.set_document_for_test(doc);
            st.fill_on_top = c["fill_on_top"].as_bool().unwrap();
            st.panel_state.entry(GRADIENT_PANEL.into()).or_default().extend(c["own"].as_object().unwrap().clone());
            let shown = &crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, GRADIENT_PANEL).unwrap()["panel"];
            let can: Vec<_> = rows.into_iter().filter(|r| crate::panels::panel_is_enabled(PanelKind::Gradient, r, &st)).collect();
            assert_eq!(serde_json::json!([{"preview_state": shown["preview_state"], "type": shown["type"],
                                           "stops": shown["stops"].as_array().unwrap().len()}, can]),
                       serde_json::json!([c["shows"], c["enabled"]]), "{}", c["name"]);
        }
    }

    // Runs test_fixtures/gradient_stop/menu_transform.json, the shared corpus
    // for the Gradient panel menu's three stop transforms (GRADIENT.md §Panel
    // menu), through the law and through the expression builtin the YAML
    // calls. The reference (`gradient_law.py`) and Swift read the same file.
    #[test]
    fn gradient_menu_transform_corpus() {
        use crate::interpreter::expr::eval;
        use crate::interpreter::expr_types::Value as EV;
        use crate::interpreter::gradient_host::{distribute_stops, reset_midpoints, reverse_stops};
        // Numbers compare as numbers (the law writes f64; the fixture has ints).
        fn same(a: &serde_json::Value, b: &serde_json::Value) -> bool {
            match (a, b) {
                (serde_json::Value::Number(x), serde_json::Value::Number(y)) => x.as_f64() == y.as_f64(),
                (serde_json::Value::Array(x), serde_json::Value::Array(y)) =>
                    x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
                (serde_json::Value::Object(x), serde_json::Value::Object(y)) =>
                    x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
                _ => a == b,
            }
        }
        let raw = read_fixture("gradient_stop/menu_transform.json");
        let corpus: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let mut ran: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
        for vec in corpus["vectors"].as_array().unwrap() {
            let name = vec["name"].as_str().unwrap();
            let op = vec["op"].as_str().unwrap();
            let (law, builtin): (fn(&serde_json::Value) -> Option<Vec<serde_json::Value>>, &str) = match op {
                "reverse" => (reverse_stops, "gradient_reversed"),
                "distribute" => (distribute_stops, "gradient_distributed"),
                "reset_midpoints" => (reset_midpoints, "gradient_midpoints_reset"),
                other => panic!("gradient_menu_transform '{}': unknown op {}", name, other),
            };
            let want = &vec["expected"];
            let got = law(&vec["stops"]);
            let ctx = serde_json::json!({"panel": {"stops": vec["stops"].clone()}});
            let via_expr = eval(&format!("{}(panel.stops)", builtin), &ctx);
            let e = ran.entry(op.to_string()).or_default();
            if want.is_null() {
                assert!(got.is_none(), "gradient_menu_transform '{}': the law must refuse, got {:?}", name, got);
                assert!(matches!(via_expr, EV::Null), "gradient_menu_transform '{}': the builtin must be null, got {:?}", name, via_expr);
                e.0 += 1;
            } else {
                let out = serde_json::Value::Array(got.unwrap_or_else(|| panic!("gradient_menu_transform '{}': refused", name)));
                assert!(same(&out, want), "gradient_menu_transform '{}': law {} != {}", name, out, want);
                match via_expr {
                    EV::List(l) => {
                        let l = serde_json::Value::Array(l);
                        assert!(same(&l, want), "gradient_menu_transform '{}': builtin {} != {}", name, l, want);
                    }
                    other => panic!("gradient_menu_transform '{}': builtin gave {:?}", name, other),
                }
                e.1 += 1;
            }
        }
        // Every op witnessed refusing AND writing, at least twice each.
        assert_eq!(ran.len(), 3, "ops run: {:?}", ran);
        for (op, (r, w)) in &ran {
            assert!(*r >= 2 && *w >= 2, "gradient_menu_transform op {} too thin: {} refused, {} written", op, r, w);
        }
        // The builtin takes exactly one argument.
        let ctx = serde_json::json!({"panel": {"stops": corpus["vectors"][0]["stops"].clone()}});
        for b in ["gradient_reversed", "gradient_distributed", "gradient_midpoints_reset"] {
            assert!(matches!(eval(&format!("{}()", b), &ctx), EV::Null), "{}()", b);
            assert!(matches!(eval(&format!("{}(panel.stops, panel.stops)", b), &ctx), EV::Null), "{}(a, b)", b);
        }
    }

    // Runs test_fixtures/gradient_stop/slider.json, the shared corpus for the
    // Gradient slider's law (GRADIENT.md, "The slider law (precisely)"). The
    // reference (`gradient_law.py`) and Swift read the same file.
    #[test]
    fn gradient_slider_corpus() {
        use crate::geometry::element::{Color, GradientStop};
        use crate::interpreter::gradient_host::{add_stop, delete_stop, drag_midpoint, drag_stop, set_midpoint};
        fn stop(v: &serde_json::Value) -> GradientStop {
            GradientStop {
                color: Color::from_hex(v["color"].as_str().unwrap()).unwrap(),
                opacity: v["opacity"].as_f64().unwrap(),
                location: v["location"].as_f64().unwrap(),
                midpoint_to_next: v["midpoint_to_next"].as_f64().unwrap(),
            }
        }
        let raw = read_fixture("gradient_stop/slider.json");
        let corpus: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let mut ran: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
        for vec in corpus["vectors"].as_array().unwrap() {
            let name = vec["name"].as_str().unwrap();
            let op = vec["op"].as_str().unwrap();
            let stops: Vec<GradientStop> = vec["stops"].as_array().unwrap().iter().map(stop).collect();
            let int = |k: &str| vec[k].as_i64().unwrap();
            // Every op's result as (stops, selected stop or None).
            let got: Option<(Vec<GradientStop>, Option<usize>)> = match op {
                "add_stop" => add_stop(&stops, &vec["location"]).map(|(s, i)| (s, Some(i))),
                "delete_stop" => delete_stop(&stops, int("index")).map(|(s, i)| (s, Some(i))),
                "drag_stop" => drag_stop(&stops, int("index"), &vec["location"], &vec["dy"]).map(|(s, i)| (s, Some(i))),
                "set_midpoint" => set_midpoint(&stops, int("pair"), &vec["value"]).map(|s| (s, None)),
                "drag_midpoint" => drag_midpoint(&stops, int("pair"), &vec["location"]).map(|s| (s, None)),
                other => panic!("gradient_slider '{}': unknown op {}", name, other),
            };
            let tally = ran.entry(op.to_string()).or_default();
            if vec["expected"].is_null() {
                assert!(got.is_none(), "gradient_slider '{}': must refuse", name);
                tally.0 += 1;
            } else {
                let (out, idx) = got.unwrap_or_else(|| panic!("gradient_slider '{}': refused", name));
                let want: Vec<GradientStop> = vec["expected"]["stops"].as_array().unwrap().iter().map(stop).collect();
                assert_eq!(out, want, "gradient_slider '{}': stops", name);
                assert_eq!(idx.map(|i| i as i64), vec["expected"]["index"].as_i64(), "gradient_slider '{}': index", name);
                tally.1 += 1;
            }
        }
        // Every op witnessed refusing and writing, as the reference requires.
        assert_eq!(ran.len(), 5, "ops run: {:?}", ran);
        for (op, (refused, written)) in &ran {
            assert!(*refused >= 1 && *written >= 3, "corpus too thin for {}: {} refused, {} written", op, refused, written);
        }
    }

    #[cfg(feature = "web")]
    #[test]
    fn stroke_apply_panel_edit_corpus() {
        use crate::geometry::element::{Color, Stroke};
        use crate::interpreter::stroke_host::{stroke_with_group, StrokeEditGroup};
        use crate::workspace::app_state::recolor_stroke;
        let raw = read_fixture("stroke_apply/panel_edit.json");
        let corpus: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let plain = Stroke::new(Color::from_hex("#000000").unwrap(), 1.0);
        let mut ran = 0usize;
        for vec in corpus["vectors"].as_array().unwrap() {
            let name = vec["name"].as_str().unwrap();
            // `base`: a literal attribute map, the NAME of a shared map, or
            // null (an element with no stroke, which takes `fallback`).
            let base_attrs = match &vec["base"] {
                serde_json::Value::String(n) => corpus[n.as_str()].clone(),
                serde_json::Value::Null => vec["fallback"].clone(),
                other => other.clone(),
            };
            let has_base = !vec["base"].is_null();
            let base = if base_attrs.is_null() {
                None
            } else {
                Some(stroke_from_attrs(&plain, &base_attrs))
            };
            let op = vec["op"].as_str().unwrap();
            if op == "color_pick" {
                let color = Color::from_hex(vec["color"].as_str().unwrap()).unwrap();
                let got = recolor_stroke(if has_base { base } else { None },
                                         color);
                let want = stroke_from_attrs(
                    &base.unwrap_or(plain),
                    &merged(&base_attrs, &vec["expected"]),
                );
                assert_eq!(got, want, "stroke_apply color_pick '{}'", name);
                ran += 1;
                continue;
            }
            assert_eq!(op, "panel_edit", "unknown op in vector '{}'", name);
            let edited = vec["edited"].as_str().unwrap();
            // The key goes to production UNTOUCHED: normalizing the flat
            // GLOBAL form (`stroke_cap`, `stroke_width`) is `from_field`'s
            // job, and the `*_global_key` vectors exist to pin exactly
            // that. This arm used to strip the prefix itself, which made
            // those three vectors pass vacuously here.
            let group = StrokeEditGroup::from_field(edited);
            if vec["expected"].is_null() {
                assert!(group.is_none(),
                        "stroke_apply '{}': '{}' must own no group", name, edited);
                ran += 1;
                continue;
            }
            let group = group.unwrap_or_else(
                || panic!("stroke_apply '{}': '{}' must own a group", name, edited));
            // A vector's `scope` (panel / global) collapses in this port:
            // the flat global `stroke_cap` and the panel field `cap` are ONE
            // slot on `StrokePanelState` — `renderer::set_app_state_field`
            // writes the same field a widget write-back does for every key
            // this corpus uses, weight included (`stroke_width` ->
            // `stroke_panel.weight`, pinned by
            // `global_stroke_width_write_lands_on_the_panel_weight`).
            // (Known exception OUTSIDE the corpus: it has no
            // `stroke_dash_align_anchors` arm — banked in STROKE.md's
            // follow-ups with the global-apply question.) Swift
            // and the reference keep two dicts, so there the marker selects
            // which one gets seeded.
            let panel = stroke_panel_from_attrs(
                &merged(&corpus["panel_defaults"], &vec["panel"]));
            let committed = vec["committed_width"].as_f64().unwrap();
            let got = stroke_with_group(base.unwrap(), &panel, group, committed);
            let want = stroke_from_attrs(
                &base.unwrap(), &merged(&base_attrs, &vec["expected"]));
            assert_eq!(got, want, "stroke_apply panel_edit '{}'", name);
            ran += 1;
        }
        assert!(ran >= 25, "stroke_apply corpus ran only {} vectors", ran);
    }

    /// **W2b-4: the same corpus through the STORE and the shared host**, the
    /// way the engine takes a Stroke panel edit. A vector's panel map is
    /// seeded into the store the way its `scope` says: the panel scope, or
    /// ONLY the flat globals (each field under the global the panel's `init:`
    /// two-way binds it to, read from the bundle). `StrokePanelState::
    /// from_store` then resolves it, and `apply_stroke_panel_to_selection`
    /// writes one selected Line. So a global vector pins the reference's
    /// panel-then-global fallback here too, and not only the group table.
    #[test]
    fn stroke_apply_corpus_through_the_store_and_the_host() {
        use crate::document::document::{Document, ElementSelection};
        use crate::document::model::Model;
        use crate::geometry::element::{Color, CommonProps, Element, LayerElem, LineElem, Stroke};
        use crate::interpreter::stroke_host::{
            apply_stroke_panel_to_selection, StrokePanelState, STROKE_PANEL,
        };
        use crate::interpreter::state_store::StateStore;
        use crate::interpreter::widget_commit::mirrored_global;

        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let spec = ws.panel(STROKE_PANEL).unwrap();
        let raw = read_fixture("stroke_apply/panel_edit.json");
        let corpus: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let plain = Stroke::new(Color::from_hex("#000000").unwrap(), 1.0);
        let line_with = |stroke: Option<Stroke>| {
            let layer = Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(Element::Line(LineElem {
                    x1: 0.0, y1: 0.0, x2: 100.0, y2: 0.0, stroke,
                    width_points: Vec::new(),
                    common: CommonProps::default(),
                    stroke_gradient: None,
                }))],
                isolated_blending: false,
                knockout_group: false,
                common: CommonProps { name: Some("L".into()), ..Default::default() },
                color: None, prints: true,
            });
            let mut model = Model::default();
            model.set_document_for_test(Document {
                layers: vec![layer], selected_layer: 0,
                selection: vec![ElementSelection::all(vec![0, 0])],
                ..Document::default()
            });
            model
        };
        let (mut ran, mut global_ran) = (0usize, 0usize);
        for vec in corpus["vectors"].as_array().unwrap() {
            if vec["op"] != "panel_edit" {
                continue;
            }
            let name = vec["name"].as_str().unwrap();
            let edited = vec["edited"].as_str().unwrap();
            let base_attrs = match &vec["base"] {
                serde_json::Value::String(n) => corpus[n.as_str()].clone(),
                other => other.clone(),
            };
            let base = (!base_attrs.is_null()).then(|| stroke_from_attrs(&plain, &base_attrs));
            let fallback = (!vec["fallback"].is_null())
                .then(|| stroke_from_attrs(&plain, &vec["fallback"]));

            let fields = merged(&corpus["panel_defaults"], &vec["panel"]);
            let fields: Vec<(String, serde_json::Value)> = fields.as_object().unwrap().iter()
                .filter(|(k, _)| !k.starts_with('_'))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let mut store = StateStore::new();
            if vec["scope"] == "global" {
                for (field, value) in &fields {
                    let global = mirrored_global(spec, field)
                        .unwrap_or_else(|| panic!("{name}: {field} has no two-way global"));
                    if !value.is_null() {
                        store.set(global, value.clone());
                    }
                }
                global_ran += 1;
            } else {
                store.init_panel(STROKE_PANEL, fields.into_iter().collect());
            }
            let sp = StrokePanelState::from_store(&store);

            let mut model = line_with(base);
            model.default_stroke = fallback;
            let before = crate::geometry::test_json::document_to_test_json(model.document());
            let wrote = apply_stroke_panel_to_selection(&mut model, &sp, edited);
            if vec["expected"].is_null() {
                assert_eq!(wrote, None, "stroke_apply '{name}': '{edited}' must write nothing");
                assert_eq!(crate::geometry::test_json::document_to_test_json(model.document()),
                           before, "stroke_apply '{name}'");
                assert!(!model.can_undo(), "stroke_apply '{name}' recorded a step");
                ran += 1;
                continue;
            }
            let effective = if base_attrs.is_null() { vec["fallback"].clone() } else { base_attrs };
            let effective_base = base.or(fallback).expect("a vector that writes has a base");
            let want = stroke_from_attrs(&effective_base, &merged(&effective, &vec["expected"]));
            let got = model.document().get_element(&vec![0usize, 0]).unwrap()
                .stroke().cloned();
            assert_eq!(got, Some(want), "stroke_apply through the store '{name}'");
            assert!(wrote.is_some(), "stroke_apply '{name}': the default was not written");
            ran += 1;
        }
        assert!(ran >= 22, "the store arm ran only {ran} panel_edit vectors");
        assert!(global_ran >= 3, "the store arm ran only {global_ran} global vectors");
    }

    // ── CHARPANEL: the field-scoped Character-panel apply law ──────
    //
    // Runs test_fixtures/character_apply/panel_edit.json — the shared corpus
    // that pins this law across the three LIVE implementations (the
    // workspace_interpreter reference, this port, and Swift JasSwift). The
    // reference states the field -> attribute-group table
    // (workspace_interpreter/character_law.py); `CharacterEditGroup` mirrors
    // it.
    //
    // A vector's `expected` is a DELTA over its base: the keys it names are
    // what the edit changed, and every key it omits must come back
    // unchanged. That is the whole point of the law, so the corpus states it
    // directly rather than re-listing whole attribute sets.

    #[cfg(feature = "web")]
    /// A fixture attribute map as `CharacterAttrs`. Every key is present in
    /// the merged map (the corpus's `element_defaults` names all sixteen),
    /// so no port's element-constructor defaults leak into the corpus.
    fn character_attrs_from_json(
        attrs: &serde_json::Value,
    ) -> crate::workspace::app_state::CharacterAttrs {
        let s = |k: &str| attrs[k].as_str().unwrap_or("").to_string();
        crate::workspace::app_state::CharacterAttrs {
            font_family: s("font_family"),
            font_size: attrs["font_size"].as_f64().unwrap_or(12.0),
            font_weight: s("font_weight"),
            font_style: s("font_style"),
            text_decoration: s("text_decoration"),
            text_transform: s("text_transform"),
            font_variant: s("font_variant"),
            baseline_shift: s("baseline_shift"),
            line_height: s("line_height"),
            letter_spacing: s("letter_spacing"),
            xml_lang: s("xml_lang"),
            aa_mode: s("aa_mode"),
            rotate: s("rotate"),
            horizontal_scale: s("horizontal_scale"),
            vertical_scale: s("vertical_scale"),
            kerning: s("kerning"),
            // The pieces hold it, not the text (`panel_presses.json`).
            no_break: false,
        }
    }

    #[cfg(feature = "web")]
    /// A fixture panel map as `CharacterPanelState`, through the production
    /// reader (`CharacterPanelState::set_field`). Unlike the Stroke corpus
    /// there is no panel-vs-global scope question: every Character control
    /// binds `panel.<field>` only.
    ///
    /// ⛔ This used to be its own field-by-field reader, a copy of
    /// `set_field`'s types — including its string-only kerning, so a kerning
    /// committed as a number (what the number_input sends) was dropped by
    /// the subject and by the test alike and the corpus agreed by
    /// construction.
    fn character_panel_from_json(
        panel: &serde_json::Value,
    ) -> crate::workspace::app_state::CharacterPanelState {
        let mut cp = crate::workspace::app_state::CharacterPanelState::default();
        for (k, v) in panel.as_object().expect("a fixture panel is an object") {
            cp.set_field(k, v);
        }
        cp
    }

    #[cfg(feature = "web")]
    #[test]
    fn character_apply_panel_edit_corpus() {
        use crate::workspace::app_state::{character_with_group, CharacterEditGroup};
        let raw = read_fixture("character_apply/panel_edit.json");
        let corpus: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let mut ran = 0usize;
        for vec in corpus["vectors"].as_array().unwrap() {
            let name = vec["name"].as_str().unwrap();
            assert_eq!(vec["op"].as_str().unwrap(), "panel_edit",
                       "character_apply '{}': unknown op", name);
            // `base` is a literal attribute delta or the NAME of a shared
            // one; either way it is a delta over `element_defaults`.
            let base_delta = match &vec["base"] {
                serde_json::Value::String(n) => corpus[n.as_str()].clone(),
                other => other.clone(),
            };
            let base_attrs = merged(&corpus["element_defaults"], &base_delta);
            let base = character_attrs_from_json(&base_attrs);
            let edited = vec["edited"].as_str().unwrap();
            let group = CharacterEditGroup::from_field(edited);
            if vec["expected"].is_null() {
                assert!(group.is_none(),
                        "character_apply '{}': '{}' must own no group",
                        name, edited);
                ran += 1;
                continue;
            }
            let group = group.unwrap_or_else(|| panic!(
                "character_apply '{}': '{}' must own a group", name, edited));
            let cp = character_panel_from_json(
                &merged(&corpus["panel_defaults"], &vec["panel"]));
            let got = character_with_group(base, &cp, group);
            let want = character_attrs_from_json(
                &merged(&base_attrs, &vec["expected"]));
            assert_eq!(got, want, "character_apply panel_edit '{}'", name);
            ran += 1;
        }
        assert!(ran >= 40, "character_apply corpus ran only {} vectors", ran);
    }

    // ── the panel defaults are the WORKSPACE's, machine-checked ─────
    //
    // The other two arms already gate this: the reference compares
    // CHARACTER_PANEL_FIELDS against workspace.json
    // (test_character_apply.py, TestTheFallbacksAreTheWorkspaceDefaults) and
    // Swift compares characterPanelDefaults the same way
    // (CharacterApplyCorpusTests, fallbacksMatchTheWorkspace). This port had
    // no equivalent check on `CharacterPanelState::default()` — and it had
    // already drifted: the struct's kerning default was `String::new()` where
    // the workspace declares "Auto". That was harmless in the APPLY only
    // because `kerning_attr` maps "" and "Auto" to the same empty attribute,
    // i.e. precisely the silent drift the other arms' gates exist to catch —
    // and it was visible in the DISPLAY, where a no-selection panel showed a
    // blank Kerning combo against the other ports' "Auto".
    //
    // `leading` is the one field where this arm's expectation is the INVERSE
    // of the other two. There the fallback table omits it deliberately —
    // absence is the sentinel for "no committed leading, take the element's
    // Auto value". This port's `leading` is a plain `f64` that cannot be
    // absent, so it must carry the declared 14.4 like any other field, and
    // the Auto value gets materialised instead (see
    // `character_panel_post_write` / the nullable-clear path).

    #[cfg(feature = "web")]
    /// `CharacterPanelState::default()` as a field-name -> value map, so the
    /// struct can be compared against the bundle key by key.
    ///
    /// Spelled out field by field on purpose: a field added to the struct
    /// without a line here fails the key-set assertion below, which is half
    /// of what the gate is for.
    fn character_panel_default_map()
        -> std::collections::BTreeMap<&'static str, serde_json::Value>
    {
        use serde_json::json;
        let d = crate::workspace::app_state::CharacterPanelState::default();
        let mut m = std::collections::BTreeMap::new();
        m.insert("font_family", json!(d.font_family));
        m.insert("style_name", json!(d.style_name));
        m.insert("font_size", json!(d.font_size));
        m.insert("leading", json!(d.leading));
        m.insert("kerning", json!(d.kerning));
        m.insert("tracking", json!(d.tracking));
        m.insert("vertical_scale", json!(d.vertical_scale));
        m.insert("horizontal_scale", json!(d.horizontal_scale));
        m.insert("baseline_shift", json!(d.baseline_shift));
        m.insert("character_rotation", json!(d.character_rotation));
        m.insert("all_caps", json!(d.all_caps));
        m.insert("small_caps", json!(d.small_caps));
        m.insert("superscript", json!(d.superscript));
        m.insert("subscript", json!(d.subscript));
        m.insert("underline", json!(d.underline));
        m.insert("strikethrough", json!(d.strikethrough));
        m.insert("language", json!(d.language));
        m.insert("anti_aliasing", json!(d.anti_aliasing));
        m.insert("no_break", json!(d.no_break));
        m.insert("snap_to_glyph_visible", json!(d.snap_to_glyph_visible));
        m.insert("snap_baseline", json!(d.snap_baseline));
        m.insert("snap_x_height", json!(d.snap_x_height));
        m.insert("snap_glyph_bounds", json!(d.snap_glyph_bounds));
        m.insert("snap_proximity_guides", json!(d.snap_proximity_guides));
        m.insert("snap_angular_guides", json!(d.snap_angular_guides));
        m.insert("snap_anchor_point", json!(d.snap_anchor_point));
        m
    }

    /// Two declared defaults are the same value even when the bundle boxed an
    /// integral default as an integer (`12`) where the struct holds `12.0`.
    /// Mirrors Swift's `sameWorkspaceValue`.
    fn same_workspace_value(a: &serde_json::Value, b: &serde_json::Value) -> bool {
        match (a.as_f64(), b.as_f64()) {
            (Some(x), Some(y)) if !a.is_boolean() && !b.is_boolean() => x == y,
            _ => a == b,
        }
    }

    #[cfg(feature = "web")]
    #[test]
    fn character_panel_defaults_match_the_workspace() {
        let bundle = std::fs::read_to_string("../workspace/workspace.json")
            .expect("read workspace.json bundle");
        let ws: serde_json::Value = serde_json::from_str(&bundle)
            .expect("workspace.json must parse");
        let state = ws["panels"]["character_panel_content"]["state"]
            .as_object()
            .expect("character_panel_content must declare panel state");
        let declared: std::collections::BTreeMap<String, serde_json::Value> =
            state.iter().map(|(k, v)| {
                let d = if v.is_object() {
                    v.get("default").cloned().unwrap_or(serde_json::Value::Null)
                } else {
                    v.clone()
                };
                (k.clone(), d)
            }).collect();
        let ours = character_panel_default_map();

        // Both directions: a workspace field the struct forgot, and a struct
        // field the workspace never declared, are both drift.
        let ours_keys: std::collections::BTreeSet<&str> =
            ours.keys().copied().collect();
        let ws_keys: std::collections::BTreeSet<&str> =
            declared.keys().map(String::as_str).collect();
        assert_eq!(ours_keys, ws_keys,
                   "CharacterPanelState fields and the workspace-declared \
                    character panel state must be the same set");

        for (field, want) in &declared {
            let got = &ours[field.as_str()];
            assert!(same_workspace_value(got, want),
                    "{}: CharacterPanelState::default() has {} but the \
                     workspace declares {}", field, got, want);
        }
    }

    // ---------------------------------------------------------------
    // CODEC FIELD SURVIVAL
    //
    // Every other codec gate in this file compares `document_to_test_json`
    // STRINGS. That catches a dropped field perfectly -- but only for fields
    // the canonical test-JSON itself emits, and the set of fields the BINARY
    // codec drops is a strict SUBSET of the set the test-JSON drops. So no
    // fixture, however saturated, can red-light a binary-codec drop through
    // the string oracle: it would be normalized back to default on the way in
    // and pass, green and vacuous.
    //
    // NOTE 2026-07-28: the SUBSET claim above was true when written and is NOT
    // true now -- the preservation wave extended canonical test-JSON to carry
    // all twelve formerly-dropped fields, so test_json drops NOTHING and binary
    // drops only fill_gradient / stroke_gradient. The oracle got STRONGER. This
    // gate stays: it is BYTE-level where the oracle is string-level.
    //
    // This gate compares at the MODEL level instead (PartialEq on PathElem),
    // which is what lets it see the fields the oracle cannot express. The
    // saturated Path below is mirrored in JasSwift/Tests/CrossLanguageTests
    // .swift (`saturatedPath`) and stated once in prose in the fixture's
    // `saturated_path` block. See transcripts/EDIT_SEMANTICS_FREEZE.md: a
    // round trip speaks to NOTHING, so it must preserve EVERYTHING.
    // ---------------------------------------------------------------

    // ---------------------------------------------------------------
    // RECT CORNER PROMOTION -- ratified answer (3): a Partial move on a
    // Rect flattens its rounding into the emitted Polygon, and the
    // control-point selection is remapped onto the corner runs.
    // Vectors: test_fixtures/algorithms/rect_corner_promotion.json, which
    // this port generates (`regenerate_rect_corner_promotion`) and JasSwift
    // (`rectCornerPromotion`) and the reference
    // (`test_rect_corner_promotion`) consume.
    // ---------------------------------------------------------------

    /// Apply one vector: the element `move_control_points` returns, as the
    /// fixture's `expected` object, and the remapped selection.
    fn rect_corner_promotion_apply(v: &serde_json::Value) -> (serde_json::Value, Vec<usize>) {
        use crate::document::document::{SelectionKind, SortedCps};
        use crate::geometry::element::*;
        let r = &v["rect"];
        let f = |k: &str| r[k].as_f64().unwrap_or_else(|| panic!("rect.{k} missing"));
        let before = Element::Rect(RectElem {
            x: f("x"), y: f("y"), width: f("width"), height: f("height"),
            rx: f("rx"), ry: f("ry"),
            fill: None, stroke: None, common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let cps: Vec<usize> = v["cps"].as_array().unwrap().iter()
            .map(|c| c.as_u64().unwrap() as usize).collect();
        let kind = SelectionKind::Partial(SortedCps::from_iter(cps));
        let after = move_control_points(&before, &kind,
                                        v["dx"].as_f64().unwrap(), v["dy"].as_f64().unwrap());
        let remapped = match remap_cp_selection_after_move(&before, &after, &kind) {
            SelectionKind::Partial(s) => s.iter().collect(),
            SelectionKind::All => panic!("a Partial move remapped to All"),
        };
        let expected = match &after {
            Element::Polygon(p) => serde_json::json!({
                "kind": "polygon",
                "points": p.points.iter().map(|&(x, y)| serde_json::json!([x, y]))
                    .collect::<Vec<_>>(),
            }),
            Element::Rect(e) => serde_json::json!({
                "kind": "rect", "x": e.x, "y": e.y, "width": e.width,
                "height": e.height, "rx": e.rx, "ry": e.ry,
            }),
            other => panic!("unexpected promotion result {other:?}"),
        };
        (expected, remapped)
    }

    /// Fill each vector's `expected` and `remapped_cps` from this port. Run with:
    ///   cargo test regenerate_rect_corner_promotion -- --ignored
    #[test]
    #[ignore]
    fn regenerate_rect_corner_promotion() {
        let path = format!("{}/algorithms/rect_corner_promotion.json", FIXTURES);
        let mut fx: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for v in fx["vectors"].as_array_mut().unwrap() {
            let (expected, remapped) = rect_corner_promotion_apply(v);
            v["expected"] = expected;
            v["remapped_cps"] = serde_json::json!(remapped);
        }
        std::fs::write(&path, serde_json::to_string_pretty(&fx).unwrap() + "\n").unwrap();
    }

    #[test]
    fn rect_corner_promotion() {
        let fx: serde_json::Value = serde_json::from_str(
            &read_fixture("algorithms/rect_corner_promotion.json")).unwrap();
        let vectors = fx["vectors"].as_array().unwrap();
        assert!(vectors.len() >= 7, "rect_corner_promotion: only {} vectors", vectors.len());
        for v in vectors {
            let name = v["name"].as_str().unwrap();
            let (got, remapped) = rect_corner_promotion_apply(v);
            let want = &v["expected"];
            assert_eq!(got["kind"], want["kind"], "{name}: kind");
            if want["kind"] == "polygon" {
                let (g, w) = (got["points"].as_array().unwrap(), want["points"].as_array().unwrap());
                assert_eq!(g.len(), w.len(), "{name}: point count");
                for (i, (a, b)) in g.iter().zip(w).enumerate() {
                    for k in 0..2 {
                        let (a, b) = (a[k].as_f64().unwrap(), b[k].as_f64().unwrap());
                        assert!((a - b).abs() < 1e-9, "{name}: point {i}[{k}] {a} != {b}");
                    }
                }
            } else {
                for k in ["x", "y", "width", "height", "rx", "ry"] {
                    let (a, b) = (got[k].as_f64().unwrap(), want[k].as_f64().unwrap());
                    assert!((a - b).abs() < 1e-9, "{name}: {k} {a} != {b}");
                }
            }
            let want_cps: Vec<usize> = v["remapped_cps"].as_array().unwrap().iter()
                .map(|c| c.as_u64().unwrap() as usize).collect();
            assert_eq!(remapped, want_cps, "{name}: remapped_cps");
        }
    }

    fn survival_gradient() -> Box<crate::geometry::element::Gradient> {
        use crate::geometry::element::*;
        Box::new(Gradient {
            gtype: GradientType::Radial,
            angle: 45.0,
            aspect_ratio: 200.0,
            method: GradientMethod::Smooth,
            dither: true,
            stroke_sub_mode: StrokeSubMode::Along,
            stops: vec![
                GradientStop { color: Color::Rgb { r: 1.0, g: 0.0, b: 0.0, a: 1.0 },
                               opacity: 100.0, location: 0.0, midpoint_to_next: 25.0 },
                GradientStop { color: Color::Rgb { r: 0.0, g: 0.0, b: 1.0, a: 1.0 },
                               opacity: 50.0, location: 100.0, midpoint_to_next: 50.0 },
            ],
            nodes: vec![],
            ..Gradient::default()
        })
    }

    /// The attribute-SATURATED Path: every optional field on the kind set to a
    /// non-default value. Mirrored by `saturatedPath()` in JasSwift.
    fn survival_saturated_path() -> crate::geometry::element::PathElem {
        use crate::geometry::element::*;
        PathElem {
            d: vec![PathCommand::MoveTo { x: 0.0, y: 0.0 },
                    PathCommand::LineTo { x: 10.0, y: 10.0 },
                    PathCommand::ClosePath],
            fill: Some(Fill { color: Color::Hsb { h: 120.0, s: 0.5, b: 0.6, a: 0.8 }, opacity: 0.6 }),
            stroke: Some(Stroke {
                color: Color::Cmyk { c: 0.1, m: 0.2, y: 0.3, k: 0.4, a: 0.9 },
                width: 4.5,
                linecap: LineCap::Round,
                linejoin: LineJoin::Bevel,
                miter_limit: 7.5,
                align: StrokeAlign::Inside,
                // Chosen so the SVG round trip is EXACT: the writer emits
                // lengths in px at 4 decimal places, so a pt value whose px
                // form is not exact at 4dp (4pt -> 5.3333px -> 3.999975pt)
                // comes back off by ~1e-5 and the cell would read DROPPED for
                // a PRECISION reason rather than an omission. 3/1.5/6/0.75 pt
                // are 4/2/8/1 px exactly. Mirrored in JasSwift.
                dash_pattern: [3.0, 1.5, 6.0, 0.75, 0.0, 0.0],
                dash_len: 4,
                dash_offset: 0.0,
                dash_align_anchors: true,
                start_arrow: Arrowhead::ClosedArrow,
                end_arrow: Arrowhead::Circle,
                start_arrow_scale: 150.0,
                end_arrow_scale: 75.0,
                arrow_align: ArrowAlign::CenterAtEnd,
                opacity: 0.75,
            }),
            width_points: vec![
                StrokeWidthPoint { t: 0.0, width_left: 1.0, width_right: 2.0 },
                StrokeWidthPoint { t: 1.0, width_left: 3.0, width_right: 4.0 },
            ],
            common: CommonProps {
                opacity: 0.5,
                mode: BlendMode::Multiply,
                transform: Some(Transform { a: 2.0, b: 0.0, c: 0.0, d: 3.0, e: 5.0, f: 7.0 }),
                locked: true,
                visibility: Visibility::Outline,
                mask: Some(Box::new(Mask {
                    subtree: Box::new(Element::Rect(RectElem {
                        x: 1.5, y: 3.0, width: 4.5, height: 6.0, rx: 0.0, ry: 0.0,
                        fill: Some(Fill::new(Color::Rgb { r: 1.0, g: 1.0, b: 1.0, a: 1.0 })),
                        stroke: None,
                        common: CommonProps::default(),
                        fill_gradient: None,
                        stroke_gradient: None,
                    })),
                    clip: true,
                    invert: true,
                    disabled: false,
                    linked: false,
                    unlink_transform: Some(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 9.0, f: 9.0 }),
                })),
                tool_origin: Some("blob_brush".to_string()),
                name: Some("name_path".to_string()),
                id: Some("id_path".to_string()),
            },
            fill_gradient: Some(survival_gradient()),
            stroke_gradient: Some(survival_gradient()),
            fill_rule: FillRule::EvenOdd,
            stroke_brush: Some("basic/calligraphic_5".to_string()),
            stroke_brush_overrides: Some("{\"angle\":30}".to_string()),
        }
    }

    /// The attribute-SATURATED Group: the container half of this gate.
    /// `isolated_blending` and `knockout_group` live on Group and Layer ONLY,
    /// so a saturated Path cannot reach them and the fixture's `fields` list
    /// held no container field at all until 2026-07-28. Mirrored by
    /// `saturatedGroup()` in JasSwift.
    ///
    /// It carries a child on purpose: an EMPTY container is a shape a codec
    /// can legitimately drop, which would confuse a structural loss with a
    /// field loss.
    fn survival_saturated_group() -> crate::geometry::element::GroupElem {
        use crate::geometry::element::*;
        let mut gc = CommonProps::default();
        gc.name = Some("name_group".to_string());
        gc.id = Some("id_group".to_string());
        GroupElem {
            children: vec![std::rc::Rc::new(Element::Rect(RectElem {
                x: 30.0, y: 40.0, width: 5.0, height: 6.0, rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::Rgb { r: 1.0, g: 1.0, b: 1.0, a: 1.0 })),
                stroke: None,
                common: CommonProps::default(),
                fill_gradient: None,
                stroke_gradient: None,
            }))],
            common: gc,
            isolated_blending: true,
            knockout_group: true,
        }
    }

    /// The Line half. Line is the one kind besides Path whose model carries
    /// `width_points`, and it is watched for that field ONLY (the fixture's
    /// `saturated_line` block says why). Every value is exact at the writer's
    /// four-decimal floor and every endpoint exact in px, so the row reads
    /// DROPPED only for an omission. Mirrored by `saturatedLine()` in JasSwift
    /// and `_survival_saturated_line()` in the reference.
    fn survival_saturated_line() -> crate::geometry::element::LineElem {
        use crate::geometry::element::*;
        let mut c = CommonProps::default();
        c.name = Some("name_line".to_string());
        c.id = Some("id_line".to_string());
        LineElem {
            x1: 0.0, y1: 0.0, x2: 30.0, y2: 15.0,
            stroke: Some(Stroke::new(Color::Rgb { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, 2.25)),
            width_points: vec![
                StrokeWidthPoint { t: 0.0, width_left: 1.0, width_right: 2.0 },
                StrokeWidthPoint { t: 0.5, width_left: 2.5, width_right: 0.5 },
                StrokeWidthPoint { t: 1.0, width_left: 3.0, width_right: 4.0 },
            ],
            common: c,
            stroke_gradient: None,
        }
    }

    fn survival_doc() -> crate::document::document::Document {
        use crate::geometry::element::*;
        let mut d = crate::document::document::Document::default();
        let mut lc = CommonProps::default();
        lc.name = Some("Layer 1".to_string());
        // The enclosing Layer is saturated too: Group and Layer are watched
        // SEPARATELY because every codec in both ports has a distinct
        // construction site per kind, so one can be repaired and the other
        // missed.
        d.layers = vec![Element::Layer(LayerElem {
            children: vec![
                std::rc::Rc::new(Element::Path(survival_saturated_path())),
                std::rc::Rc::new(Element::Group(survival_saturated_group())),
                std::rc::Rc::new(Element::Line(survival_saturated_line())),
            ],
            common: lc,
            isolated_blending: true,
            knockout_group: true,
            color: Some("#4a90d9".into()), prints: false,
        })];
        d
    }

    fn survival_first_path(
        d: &crate::document::document::Document,
    ) -> Option<crate::geometry::element::PathElem> {
        use crate::geometry::element::Element;
        let kids = match d.layers.first()? { Element::Layer(e) => &e.children, _ => return None };
        match kids.first()?.as_ref() { Element::Path(p) => Some(p.clone()), _ => None }
    }

    fn survival_first_layer(
        d: &crate::document::document::Document,
    ) -> Option<crate::geometry::element::LayerElem> {
        use crate::geometry::element::Element;
        match d.layers.first()? { Element::Layer(e) => Some(e.clone()), _ => None }
    }

    fn survival_first_group(
        d: &crate::document::document::Document,
    ) -> Option<crate::geometry::element::GroupElem> {
        use crate::geometry::element::Element;
        let kids = match d.layers.first()? { Element::Layer(e) => &e.children, _ => return None };
        kids.iter().find_map(|c| match c.as_ref() {
            Element::Group(g) => Some(g.clone()),
            _ => None,
        })
    }

    fn survival_first_line(
        d: &crate::document::document::Document,
    ) -> Option<crate::geometry::element::LineElem> {
        use crate::geometry::element::Element;
        let kids = match d.layers.first()? { Element::Layer(e) => &e.children, _ => return None };
        kids.iter().find_map(|c| match c.as_ref() {
            Element::Line(l) => Some(l.clone()),
            _ => None,
        })
    }

    /// PRESERVED / DROPPED for each watched field of `after` against `before`.
    ///
    /// Takes the whole DOCUMENT on each side rather than the Path alone,
    /// because four of the watched fields are container fields that no leaf
    /// can carry.
    fn survival_row(
        before_doc: &crate::document::document::Document,
        after_doc: &crate::document::document::Document,
    ) -> Vec<(&'static str, &'static str)> {
        let before = survival_first_path(before_doc)
            .expect("the saturated doc has a Path");
        let before = &before;
        let a = match survival_first_path(after_doc) {
            Some(a) => a,
            None => panic!("codec_field_survival: the saturated Path did not survive the \
                            round trip AT ALL -- every field row below is meaningless"),
        };
        let a = &a;
        // The two containers. A missing one is a STRUCTURAL loss, not a field
        // loss, so it panics rather than reporting DROPPED four times and
        // inviting the reader to fix the wrong thing.
        let bl = survival_first_layer(before_doc).expect("the saturated doc has a Layer");
        let al = survival_first_layer(after_doc).unwrap_or_else(|| panic!(
            "codec_field_survival: the saturated Layer did not survive the round trip \
             AT ALL -- the layer.* rows below would be meaningless"));
        let bg = survival_first_group(before_doc).expect("the saturated doc has a Group");
        let ag = survival_first_group(after_doc).unwrap_or_else(|| panic!(
            "codec_field_survival: the saturated Group did not survive the round trip \
             AT ALL -- the group.* rows below would be meaningless"));
        let bn = survival_first_line(before_doc).expect("the saturated doc has a Line");
        let an = survival_first_line(after_doc).unwrap_or_else(|| panic!(
            "codec_field_survival: the saturated Line did not survive the round trip \
             AT ALL -- the line.* rows below would be meaningless"));
        let s = |ok: bool| if ok { "PRESERVED" } else { "DROPPED" };
        vec![
            ("common.locked", s(a.common.locked == before.common.locked)),
            ("common.mask", s(a.common.mask == before.common.mask)),
            ("common.mode", s(a.common.mode == before.common.mode)),
            ("common.tool_origin", s(a.common.tool_origin == before.common.tool_origin)),
            ("common.visibility", s(a.common.visibility == before.common.visibility)),
            ("fill_gradient", s(a.fill_gradient == before.fill_gradient)),
            ("fill_rule", s(a.fill_rule == before.fill_rule)),
            ("group.isolated_blending", s(ag.isolated_blending == bg.isolated_blending)),
            ("group.knockout_group", s(ag.knockout_group == bg.knockout_group)),
            ("layer.color", s(al.color == bl.color)),
            ("layer.isolated_blending", s(al.isolated_blending == bl.isolated_blending)),
            ("layer.knockout_group", s(al.knockout_group == bl.knockout_group)),
            ("line.width_points", s(an.width_points == bn.width_points)),
            ("stroke.align", s(a.stroke.map(|x| x.align) == before.stroke.map(|x| x.align))),
            ("stroke.arrow_align", s(a.stroke.map(|x| x.arrow_align) == before.stroke.map(|x| x.arrow_align))),
            ("stroke.dash_align_anchors",
             s(a.stroke.map(|x| x.dash_align_anchors) == before.stroke.map(|x| x.dash_align_anchors))),
            // The ACTIVE slice, not the fixed six-slot array: the two ports
            // store the pattern differently (Rust [f64; 6] + dash_len, Swift a
            // Vec), and `dash_array()` / `dashPattern` is the shape they share.
            ("stroke.dash_pattern",
             s(a.stroke.map(|x| x.dash_array().to_vec()) == before.stroke.map(|x| x.dash_array().to_vec()))),
            ("stroke.miter_limit",
             s(a.stroke.map(|x| x.miter_limit) == before.stroke.map(|x| x.miter_limit))),
            ("stroke.end_arrow", s(a.stroke.map(|x| x.end_arrow) == before.stroke.map(|x| x.end_arrow))),
            ("stroke.end_arrow_scale",
             s(a.stroke.map(|x| x.end_arrow_scale) == before.stroke.map(|x| x.end_arrow_scale))),
            ("stroke.start_arrow", s(a.stroke.map(|x| x.start_arrow) == before.stroke.map(|x| x.start_arrow))),
            ("stroke.start_arrow_scale",
             s(a.stroke.map(|x| x.start_arrow_scale) == before.stroke.map(|x| x.start_arrow_scale))),
            ("stroke_brush", s(a.stroke_brush == before.stroke_brush)),
            ("stroke_brush_overrides", s(a.stroke_brush_overrides == before.stroke_brush_overrides)),
            ("stroke_gradient", s(a.stroke_gradient == before.stroke_gradient)),
            ("width_points", s(a.width_points == before.width_points)),
        ]
    }

    #[test]
    fn codec_field_survival() {
        let raw = read_fixture("expected/codec_field_survival.json");
        let fx: serde_json::Value = serde_json::from_str(&raw)
            .expect("codec_field_survival.json is not valid JSON");
        let fields: Vec<String> = fx["fields"].as_array().unwrap().iter()
            .map(|v| v.as_str().unwrap().to_string()).collect();
        assert!(!fields.is_empty(), "codec_field_survival: the field list is empty");

        let doc = survival_doc();

        let via_json = test_json_to_document(&document_to_test_json(&doc));
        let via_bin = binary_to_document(&document_to_binary(&doc, false))
            .expect("binary round trip of the saturated doc");
        let via_svg = svg_to_document(&document_to_svg(&doc));

        for (codec, rt) in [("test_json", &via_json), ("binary", &via_bin), ("svg", &via_svg)] {
            let got = survival_row(&doc, rt);
            assert_eq!(got.len(), fields.len(),
                "codec_field_survival: the gate watches {} fields, the fixture declares {}",
                got.len(), fields.len());
            for (field, actual) in got {
                assert!(fields.iter().any(|f| f == field),
                    "codec_field_survival: field '{}' is watched by the gate but absent \
                     from the fixture's `fields` list", field);
                // A `port_overrides` entry means the two ports measurably
                // disagree on this cell today; this port is asserted to produce
                // the OTHER value, so closing the divergence reds this gate
                // until the entry is deleted.
                let override_val = fx["port_overrides"]["entries"].as_array().unwrap().iter()
                    .find(|e| e["codec"] == codec && e["field"] == field && e["port"] == "rust")
                    .and_then(|e| e["value"].as_str());
                let expected = override_val.unwrap_or_else(|| {
                    fx["survival"][codec][field].as_str().unwrap_or_else(|| panic!(
                        "codec_field_survival: fixture declares no cell for {}/{}", codec, field))
                });
                assert_eq!(expected, actual,
                    "codec_field_survival: {}/{} -- fixture says {}, rust measured {}{}",
                    codec, field, expected, actual,
                    if override_val.is_some() {
                        " (a port_overrides entry pins this cell; if the divergence closed, \
                          delete the entry)"
                    } else { "" });
            }
        }
    }

    // ---------------------------------------------------------------
    // BINARY WIRE -- the byte-level gate
    //
    // RULED 2026-07-27 together with the codec's per-tag trailing extension:
    // every OTHER codec gate compares canonical test-JSON strings, and the
    // fields the binary codec drops are a strict SUBSET of the fields that
    // string oracle also drops. So a one-port slot mismatch in `pack_element`
    // would land SILENTLY -- extending a format whose divergences we cannot
    // see is not acceptable. Coverage gap
    // `codec-string-oracle-cannot-see-a-dropped-field` is the record.
    //
    // This gate compares BYTES against ONE shared golden
    // (test_fixtures/expected/binary_wire.json), which is what makes it a
    // cross-port statement: a port that drifts cannot fix itself by editing
    // its own literal, because there is no per-port literal to edit. The
    // fixture also declares the per-tag ARITY the trailing append is defined
    // against, asserted here through `packed_element_slot_count`.
    //
    // Twin: `binaryWire` in JasSwift/Tests/CrossLanguageTests.swift.
    // ---------------------------------------------------------------

    /// One element per wire tag, in the fixture's `tag_arity` key order.
    /// Mirrored by `wireTagElements()` in JasSwift. The CONTENT is
    /// deliberately minimal: arity is a property of the tag, not of the
    /// values, so a shape with fewer numbers makes the pinned bytes readable.
    fn wire_tag_elements() -> Vec<crate::geometry::element::Element> {
        use crate::geometry::element::*;
        use crate::geometry::live::*;
        let c = CommonProps::default;
        vec![
            Element::Layer(LayerElem { children: vec![], isolated_blending: false,
                                       knockout_group: false, common: c(), color: None, prints: true }),
            Element::Group(GroupElem { children: vec![], isolated_blending: false,
                                       knockout_group: false, common: c() }),
            Element::Line(LineElem { x1: 0.0, y1: 0.0, x2: 1.0, y2: 1.0, stroke: None,
                                     width_points: vec![], common: c(),
                                     stroke_gradient: None }),
            Element::Rect(RectElem { x: 0.0, y: 0.0, width: 1.0, height: 2.0, rx: 0.0, ry: 0.0,
                                     fill: None, stroke: None, common: c(),
                                     fill_gradient: None, stroke_gradient: None }),
            Element::Ellipse(EllipseElem { cx: 0.0, cy: 0.0, rx: 1.0, ry: 1.0, fill: None, stroke: None,
                                         common: c(), fill_gradient: None,
                                         stroke_gradient: None }),
            Element::Ellipse(EllipseElem { cx: 0.0, cy: 0.0, rx: 1.0, ry: 2.0, fill: None,
                                           stroke: None, common: c(), fill_gradient: None,
                                           stroke_gradient: None }),
            Element::Polyline(PolylineElem { points: vec![(0.0, 0.0), (1.0, 1.0)], fill: None,
                                             stroke: None, common: c(), fill_gradient: None,
                                             stroke_gradient: None }),
            Element::Polygon(PolygonElem { points: vec![(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)],
                                           fill: None, stroke: None, common: c(),
                                           fill_gradient: None, stroke_gradient: None }),
            Element::Path(PathElem { d: vec![PathCommand::MoveTo { x: 0.0, y: 0.0 },
                                             PathCommand::LineTo { x: 1.0, y: 1.0 }],
                                     fill: None, stroke: None, width_points: vec![],
                                     common: c(), fill_gradient: None, stroke_gradient: None,
                                     fill_rule: FillRule::NonZero, stroke_brush: None,
                                     stroke_brush_overrides: None }),
            Element::Text(TextElem::from_string(1.0, 2.0, "hi", "Arial", 12.0, "normal",
                                                "normal", "none", 10.0, 12.0, None, None, c())),
            Element::TextPath(TextPathElem::from_string(
                vec![PathCommand::MoveTo { x: 0.0, y: 0.0 },
                     PathCommand::LineTo { x: 1.0, y: 1.0 }],
                "hi", 0.0, "Arial", 12.0, "normal", "normal", "none", None, None, c())),
            Element::Live(LiveVariant::Reference(
                ReferenceElem::new(ElementRef("m1".to_string()), c()))),
        ]
    }

    /// Every LIVE kind, which all share `tag_arity["live"]`.
    fn wire_live_elements() -> Vec<crate::geometry::element::Element> {
        use crate::geometry::element::*;
        use crate::geometry::live::*;
        let c = CommonProps::default;
        vec![
            Element::Live(LiveVariant::CompoundShape(CompoundShape {
                operation: CompoundOperation::Union, operands: vec![],
                fill: None, stroke: None, common: c() })),
            Element::Live(LiveVariant::Reference(
                ReferenceElem::new(ElementRef("m1".to_string()), c()))),
            Element::Live(LiveVariant::Recorded(RecordedElem::new(vec![], vec![], c()))),
            Element::Live(LiveVariant::Generated(GeneratedElem::new(
                "spiral".to_string(), serde_json::Value::Object(Default::default()), c()))),
        ]
    }

    /// The document a named wire case packs. Mirrored by `wireCaseDocument`
    /// in JasSwift -- the two constructions ARE the thing being compared, so
    /// they must stay identical shape for identical shape.
    fn wire_case_document(name: &str) -> crate::document::document::Document {
        use crate::document::document::Document;
        use crate::geometry::element::*;
        let layer = |kids: Vec<Element>| Element::Layer(LayerElem {
            children: kids.into_iter().map(std::rc::Rc::new).collect(),
            isolated_blending: false, knockout_group: false,
            common: CommonProps::default(),
            color: None, prints: true,
        });
        let doc = |kids: Vec<Element>| Document {
            // No page: the default one's id is another at every run.
            layers: vec![layer(kids)], selected_layer: 0, artboards: vec![], ..Document::default()
        };
        match name {
            // Every non-text, non-live tag at its default, so the arity of
            // each is visible in the bytes.
            "shapes_default" => doc(wire_tag_elements().into_iter()
                .filter(|e| !matches!(e, Element::Text(_) | Element::TextPath(_)
                                        | Element::Live(_) | Element::Layer(_)))
                .collect()),
            // Text and TextPath, split out because the tspan payload is where
            // the two ports are KNOWN to diverge (see the fixture's
            // `port_hex`).
            "text_default" => doc(wire_tag_elements().into_iter()
                .filter(|e| matches!(e, Element::Text(_) | Element::TextPath(_)))
                .collect()),
            "live_default" => doc(wire_live_elements()),
            // The extension's whole reason for existing, at non-default
            // values: a masked, blend-moded, tool-tagged, brushed Path.
            "saturated_extension" => doc(vec![Element::Path(survival_saturated_path())]),
            other => panic!("binary_wire: unknown case '{other}'"),
        }
    }

    /// The paint a live element holds itself survives the two codecs that carry
    /// a document inside the app, on every kind that can hold one. The wire case
    /// above holds no paint, so it cannot see a kind whose slots are not read.
    #[test]
    fn every_live_kind_keeps_the_paint_it_holds_itself() {
        use crate::document::document::Document;
        use crate::geometry::element::*;
        let layer = |kid: &Element| Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(kid.clone())], isolated_blending: false,
                knockout_group: false, common: CommonProps::default(), color: None, prints: true })],
            ..Document::default()
        };
        for plain in wire_live_elements() {
            let painted = with_stroke(
                &with_fill(&plain, Some(Fill::new(Color::rgb(1.0, 0.0, 0.0)))),
                Some(Stroke::new(Color::BLACK, 3.0)));
            let doc = layer(&painted);
            let binary = binary_to_document(&document_to_binary(&doc, false)).unwrap();
            let json = test_json_to_document(&document_to_test_json(&doc));
            for (codec, back) in [("binary", binary), ("json", json)] {
                assert_eq!(*back.layers[0].children().unwrap()[0], painted, "{codec}");
            }
        }
    }

    /// A Transformed wrapper holds no paint of its own: `fill()` answers with the
    /// child's, and storing that would say it twice.
    #[test]
    fn a_transformed_wrapper_stores_no_paint_of_its_own() {
        use crate::geometry::element::*;
        use crate::geometry::live::{LiveVariant, TransformedElem};
        let Element::Rect(rect) = &wire_tag_elements()[3] else { panic!("the rect") };
        let child = with_fill(&Element::Rect(rect.clone()), Some(Fill::new(Color::BLACK)));
        let wrapper = LiveVariant::Transformed(TransformedElem::new(
            std::rc::Rc::new(child), Transform::default(), true));
        assert_eq!(wrapper.own_paint(), (None, None));
    }

    fn wire_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Regeneration helper after an INTENTIONAL codec change. Run with:
    ///   cargo test print_binary_wire_hex -- --ignored --nocapture
    #[test]
    #[ignore]
    fn print_binary_wire_hex() {
        for e in wire_tag_elements() {
            println!("ARITY {} = {}", crate::geometry::binary::element_tag_label(&e),
                     crate::geometry::binary::packed_element_slot_count(&e));
        }
        for name in ["shapes_default", "text_default", "live_default",
                     "saturated_extension"] {
            println!("CASE {} = {}", name,
                     wire_hex(&document_to_binary(&wire_case_document(name), false)));
        }
    }

    #[test]
    fn binary_wire() {
        let raw = read_fixture("expected/binary_wire.json");
        let fx: serde_json::Value = serde_json::from_str(&raw)
            .expect("binary_wire.json is not valid JSON");

        // (1) ARITY. Every tag's packed slot count is declared as data and
        // asserted here, so a slot added to one port and not the other cannot
        // hide behind a compensating change elsewhere in the array.
        let arity = fx["tag_arity"].as_object().expect("tag_arity object");
        let mut seen: Vec<String> = Vec::new();
        for elem in wire_tag_elements().iter().chain(wire_live_elements().iter()) {
            let label = crate::geometry::binary::element_tag_label(elem);
            let want = arity.get(label)
                .unwrap_or_else(|| panic!("binary_wire: tag_arity declares no '{label}'"))
                .as_u64().expect("tag_arity value is an integer") as usize;
            let got = crate::geometry::binary::packed_element_slot_count(elem);
            assert_eq!(got, want,
                "binary_wire: TAG '{label}' packs {got} slots, the fixture declares {want}");
            if !seen.iter().any(|s| s == label) { seen.push(label.to_string()); }
        }
        assert_eq!(seen.len(), arity.len(),
            "binary_wire: the gate reaches {} tags, the fixture declares {} -- every tag \
             must be watched", seen.len(), arity.len());

        // (2) BYTES. One shared golden per case, uncompressed so the pinned
        // string is the msgpack itself rather than a deflate stream.
        for case in fx["cases"].as_array().expect("cases array") {
            let name = case["name"].as_str().expect("case name");
            let expected = case["port_hex"].get("rust").and_then(|v| v.as_str())
                .unwrap_or_else(|| case["hex"].as_str().expect("case hex"));
            // A case may hold its document, as canonical JSON, instead of a name.
            let packed = case.get("document").map_or_else(|| wire_case_document(name), |d| test_json_to_document(&d.to_string()));
            let got = wire_hex(&document_to_binary(&packed, false));
            assert_eq!(got, expected,
                "binary_wire: case '{name}' bytes changed. If the codec changed on \
                 PURPOSE, regenerate with `cargo test print_binary_wire_hex -- --ignored \
                 --nocapture` and update the SHARED fixture, which will red the other \
                 port until it agrees.");
            // The bytes must also decode -- a pinned string that no longer
            // parses would be a green gate over a broken codec.
            let doc = binary_to_document(&crate::geometry::binary::unhex_for_tests(expected))
                .unwrap_or_else(|e| panic!("binary_wire: case '{name}' does not decode: {e}"));
            assert!(!doc.layers.is_empty(), "binary_wire: case '{name}' decoded to no layers");
            if case.get("document").is_some() {
                assert_eq!(document_to_test_json(&doc), document_to_test_json(&packed), "binary_wire: case '{name}' decodes to another document");
            }
        }
    }

    /// A `jas:`-prefixed attribute obliges the root `<svg>` to declare the
    /// namespace: a strict XML parser rejects an undeclared prefix, and it
    /// rejects the WHOLE DOCUMENT, not the attribute. `jas:tool-origin` is the
    /// case the saturated `codec_field_survival` fixture cannot see, because a
    /// saturated path also carries arrowheads and the arrowheads pull the
    /// namespace in by themselves.
    ///
    /// The element here is what Blob Brush actually commits: a tool-origin tag
    /// and no arrowheads. Mirrors `svgToolOriginSurvivesWithoutArrowheads` in
    /// JasSwift/Tests/CrossLanguageTests.swift.
    #[test]
    fn svg_tool_origin_survives_without_arrowheads() {
        use crate::geometry::element::*;
        let mut common = CommonProps::default();
        common.tool_origin = Some("blob_brush".to_string());
        let path = Element::Path(PathElem {
            d: vec![PathCommand::MoveTo { x: 0.0, y: 0.0 },
                    PathCommand::LineTo { x: 10.0, y: 10.0 }],
            fill: None,
            stroke: Some(Stroke::new(Color::Rgb { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, 2.0)),
            width_points: vec![],
            common,
            fill_gradient: None,
            stroke_gradient: None,
            fill_rule: FillRule::NonZero,
            stroke_brush: None,
            stroke_brush_overrides: None,
        });
        let mut lc = CommonProps::default();
        lc.name = Some("L".to_string());
        let mut doc = crate::document::document::Document::default();
        doc.layers = vec![Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(path)],
            common: lc,
            isolated_blending: false,
            knockout_group: false,
            color: None, prints: true,
        })];

        let svg = document_to_svg(&doc);
        assert!(svg.contains("jas:tool-origin=\"blob_brush\""),
                "the writer must emit jas:tool-origin; got:\n{}", svg);
        assert!(svg.contains("xmlns:jas="),
                "a jas:-prefixed attribute obliges the root <svg> to declare \
                 xmlns:jas; got:\n{}", svg);

        let back = svg_to_document(&svg);
        let kids = match back.layers.first() {
            Some(Element::Layer(l)) => l.children.len(),
            _ => 0,
        };
        assert_eq!(kids, 1,
            "the round-tripped document lost its content entirely -- an \
             undeclared namespace prefix makes a strict parser reject the \
             whole file");
        match back.layers.first() {
            Some(Element::Layer(l)) => match l.children.first().map(|c| c.as_ref()) {
                Some(Element::Path(p)) => assert_eq!(
                    p.common.tool_origin.as_deref(), Some("blob_brush"),
                    "tool origin did not survive the SVG round trip"),
                other => panic!("expected a Path, got {:?}", other),
            },
            other => panic!("expected a Layer, got {:?}", other),
        }
    }

    #[test]
    fn state_defaults() {
        let json = state_defaults_json();
        assert_workspace_fixture("state_defaults", &json);
    }

    #[test]
    fn shortcut_structure() {
        let json = shortcut_structure_json();
        assert_workspace_fixture("shortcut_structure", &json);
    }

    #[cfg(feature = "web")]
    /// CONTAINER-SEEDED EQUIVALENCE: an operation on a group must equal the
    /// same operation on its sole member.
    ///
    /// Council O3.1. Candidate 3 of `QUEUE-finding-defects-better.md`, scored
    /// by Starbuck at arbitration as reaching 5 of the 8 known defects
    /// outright — the highest of the four candidates, and the ONLY one that
    /// reaches premises nobody wrote down, because it needs no one to have
    /// anticipated anything.
    ///
    /// THE LAW. Every one of those eight defects fired on the same input: A
    /// SELECTED CONTAINER. Each was a function that answered correctly for a
    /// leaf and wrongly — or silently not at all — for a group wrapping that
    /// same leaf. So: take a corpus case, wrap its selected element in a
    /// single-child group, run the identical action against the identical
    /// selection path (wrapping IN PLACE leaves the path unchanged, and the
    /// group is now what is selected), and require the two results to agree
    /// once the wrapper is removed.
    ///
    /// NO GOLDEN IS INVOLVED, which is what makes this cheap and what makes it
    /// reach defects nobody predicted. It compares the app against ITSELF under
    /// a transformation that must not matter. A shared defect — both ports
    /// wrong identically, which was six of the original eight — is invisible to
    /// every differential gate we own and visible here.
    #[test]
    fn an_operation_on_a_group_equals_the_same_operation_on_its_member() {
        use crate::geometry::element::{CommonProps, Element, GroupElem};

        // Actions whose MEANING changes with a container, so the relation does
        // not hold and saying so is not a cop-out. Each needs a reason.
        const EXEMPT: &[(&str, &str)] = &[
            ("group", "wrapping the target is the operation's own subject"),
            ("ungroup", "likewise, in reverse"),
            ("ungroup_all", "likewise"),
            ("promote_to_concept", "container identity is the payload"),
            ("make_instance", "same"),
            ("new_symbol", "same"),
            ("place_instance", "same"),
            ("redefine_symbol", "same: the group becomes the master"),
            ("detach_instances", "a group that holds an instance is no instance (PANELS.md)"),
        ];

        /// Wrap the element at `path` in a single-child group, marked so it can
        /// be found again after the operation has run.
        fn wrap_at(doc: &mut crate::document::document::Document, path: &[usize]) -> bool {
            if path.len() != 2 { return false; }        // top-level child only
            let Some(layer) = doc.layers.get_mut(path[0]) else { return false };
            let Some(kids) = layer.children_mut() else { return false };
            let Some(slot) = kids.get_mut(path[1]) else { return false };
            let inner = (**slot).clone();
            if inner.is_group_or_layer() { return false; }   // leaves only
            *slot = std::rc::Rc::new(Element::Group(GroupElem {
                children: vec![std::rc::Rc::new(inner)],
                common: CommonProps { name: Some("__seed_wrapper__".into()),
                                      ..CommonProps::default() },
                isolated_blending: false,
                knockout_group: false,
            }));
            true
        }

        /// Remove the wrappers again, so the two documents are comparable.
        fn unwrap_seeds(el: &Element) -> Element {
            let mut out = el.clone();
            if let Some(kids) = out.children_mut() {
                let mut next: Vec<std::rc::Rc<Element>> = Vec::with_capacity(kids.len());
                for k in kids.iter() {
                    let cleaned = unwrap_seeds(k);
                    let is_seed = matches!(&cleaned, Element::Group(g)
                        if g.common.name.as_deref() == Some("__seed_wrapper__"));
                    if is_seed {
                        if let Element::Group(g) = &cleaned {
                            // An operation may TRANSFORM the wrapper (Scale,
                            // Rotate, Shear on a selected group). Dropping the
                            // wrapper dropped that transform, so every transform
                            // read as a disagreement by construction. Compose it
                            // into each child instead: the child's world
                            // transform is wrapper ∘ child (2026-10-16).
                            for gc in &g.children {
                                match &g.common.transform {
                                    Some(w) => {
                                        let mut c = (**gc).clone();
                                        let composed = match c.common().transform {
                                            Some(t) => w.multiply(&t),
                                            None => *w,
                                        };
                                        c.common_mut().transform = Some(composed);
                                        next.push(std::rc::Rc::new(c));
                                    }
                                    None => next.push(gc.clone()),
                                }
                            }
                        }
                    } else {
                        next.push(std::rc::Rc::new(cleaned));
                    }
                }
                *kids = next;
            }
            out
        }

        // KNOWN DISAGREEMENTS. Landing these as a pinned list rather than as a
        // lowered floor is deliberate: the valuable direction is that a NEW
        // disagreement reds, and that works from the first run. Each row was
        // filed as a QUESTION, not an accepted answer -- declaring them
        // "artifacts" on reasoning alone would be the confident-and-wrong row
        // this project keeps catching itself writing.
        //
        // TRIAGED 2026-07-30 (Flask, seat `TRIAGE-container-seeded-seven.md`),
        // by reproducing each one and READING THE BYTES rather than arguing.
        // The theory that all seven were artifacts DID NOT SURVIVE: three are,
        // four were a real defect and are now fixed.
        //
        //   menu_lock / menu_hide: the flag lands on the WRAPPER and this
        //   comparison strips it -- measured, `"locked":true` vs `false` and
        //   `"invisible"` vs `"preview"`. Both CASCADE (`effective_locked` /
        //   `effective_visibility`), so the artist-visible result is identical.
        //   CONFIRMED artifact.
        //
        //   make_compound_shape: the group version carries one extra nesting
        //   level, because the wrapper survived as a compound-shape OPERAND --
        //   which BOOLEAN.md §operands explicitly permits -- and `unwrap_seeds`
        //   does not recurse into a LiveElement's operands. The relation is
        //   comparing two structures that are correctly different. CONFIRMED
        //   artifact.
        //
        //   THE FOUR BOOLEAN ROWS ARE GONE, and their absence is the gate:
        //   union / subtract_front / intersection / exclude on a container
        //   produced UNPAINTED, UNSTROKED artwork wearing the container's name
        //   (`"fill":null, "name":"__seed_wrapper__"`). Not a semantic question
        //   -- BOOLEAN.md settles both halves, §operands making a group a
        //   legitimate operand and §paint taking "the frontmost operand's fill,
        //   stroke, opacity and blend mode" -- but an implementation that could
        //   not apply the settled rule to a container, because `fill()` and
        //   `stroke()` both end `_ => None`. Fixed at every one of the six
        //   container-reading paint sites plus the `common` reads beside them;
        //   see `operand_leaves` / `source_common` /
        //   `geometry::element::resolved_fill` and the unit twins in
        //   controller.rs (`a_boolean_over_a_grouped_operand_paints_like_the_bare_leaf`).
        //
        // Removing a row here still requires either a fix or a recorded ruling.
        const KNOWN: &[&str] = &[
            "make_compound_shape.json::make_compound_shape_two_rects",
            // The four Alt+click compound-creating variants are make_compound_shape
            // with another operation: the wrappers survive as the LIVE element's
            // operands, which `unwrap_seeds` cannot reach (`children_mut` is None
            // for a live element). Same artifact, same mechanism, read at
            // `element.rs` `children_mut` (2026-10-10).
            "boolean.json::boolean_union_compound_overlapping_rects",
            "boolean.json::boolean_subtract_front_compound_overlapping_rects",
            "boolean.json::boolean_intersection_compound_overlapping_rects",
            "boolean.json::boolean_exclude_compound_overlapping_rects",
            "menu_object_ops.json::menu_lock_two_rects",
            "menu_object_ops.json::menu_hide_two_rects",
            // Row 512's MAKE cases: the same artifact again.
            "compound_layer_actions.json::make_compound_shape_of_one_bar_turned_wears_no_transform",
            "compound_layer_actions.json::make_compound_shape_of_bars_turned_together_wears_no_transform",
            // Route 4 slice 5 (2026-10-16): Scale wraps WHATEVER is selected, so
            // the seeded version is wrapper{group{rect}} where the plain one is
            // wrapper{rect}, around a byte-identical rect (MEASURED, both JSONs
            // printed). The seed group sits inside a LIVE element, which
            // `unwrap_seeds` cannot reach: the make_compound_shape mechanism.
            "transform_options_actions.json::scale_options_confirm_uniform_150",
            "transform_options_actions.json::scale_options_confirm_uniform_150_strokes_off",
            "transform_options_actions.json::scale_options_confirm_uniform_150_corners_off_named",
            "transform_options_actions.json::scale_options_confirm_copy_nonuniform",
        ];

        // Release and Expand reach a compound inside a selected group and select
        // what they put in its place, INSIDE the wrapper ([0,1,0], not [0,1]).
        // `unwrap_seeds` remaps layers but not selection paths, so only
        // `selection` differs; the LAYERS are required to be equal, below.
        // Mirrors Swift's `seedKnownBySelection`.
        const KNOWN_BY_SELECTION: &[&str] = &[
            "compound_layer_actions.json::release_compound_shape_restores_its_operands",
            "compound_layer_actions.json::release_a_turned_compound_leaves_its_operands_in_place",
            "compound_layer_actions.json::expand_a_turned_compound",
            "compound_layer_actions.json::expand_compounds_of_an_old_file",
            "compound_layer_actions.json::expand_a_named_compound_carries_its_name_and_paint",
            "compound_layer_actions.json::release_compound_shapes_inside_and_beside_scaled_shapes",
            "compound_layer_actions.json::expand_compound_shapes_inside_and_beside_scaled_shapes",
        ];

        let mut checked = 0usize;
        let mut disagreements: Vec<String> = Vec::new();
        let mut seen_known: Vec<String> = Vec::new();

        for fname in ACTION_FIXTURES {
            let raw = read_fixture(&format!("actions/{fname}"));
            let cases: serde_json::Value = match serde_json::from_str(&raw) {
                Ok(v) => v, Err(_) => continue,
            };
            let Some(arr) = cases.as_array() else { continue };
            for tc in arr {
                let Some(setup) = tc["setup_svg"].as_str() else { continue };
                let sel = match tc["selection"].as_array() { Some(s) => s, None => continue };
                if sel.is_empty() { continue; }
                // EVERY selected leaf gets wrapped, not just a lone one. The
                // first cut required a single target and seeded ZERO cases --
                // the corpus is overwhelmingly two- and three-target
                // selections, and the anti-vacuity floor is the only reason
                // that was noticed rather than reported as a clean run.
                //
                // Wrapping IN PLACE is what makes multi-target safe: each
                // wrapper takes the slot its element occupied, so no index
                // moves and every selection path stays valid and now names a
                // group.
                let paths: Vec<Vec<usize>> = sel.iter()
                    .filter_map(|p| p.as_array())
                    .map(|p| p.iter().filter_map(|n| n.as_u64()).map(|n| n as usize).collect())
                    .collect();
                let acts = tc["actions"].as_array().cloned().unwrap_or_default();
                if acts.iter().any(|a| {
                    let n = a["action"].as_str().unwrap_or("");
                    EXEMPT.iter().any(|(e, _)| *e == n)
                }) { continue; }

                let svg = read_fixture(&format!("svg/{setup}"));
                let mut wrapped_doc = svg_to_document(&svg);
                let mut any = false;
                for path in &paths {
                    if wrap_at(&mut wrapped_doc, path) { any = true; }
                }
                if !any { continue; }
                let wrapped_svg = document_to_svg(&wrapped_doc);

                let plain = crate::recorder::replay::run_action_case(tc, &svg);
                let seeded = crate::recorder::replay::run_action_case(tc, &wrapped_svg);

                let mut plain_doc = plain.tabs[plain.active_tab].model.document().clone();
                let mut seeded_doc = seeded.tabs[seeded.active_tab].model.document().clone();
                plain_doc.layers = plain_doc.layers.iter().map(unwrap_seeds).collect();
                seeded_doc.layers = seeded_doc.layers.iter().map(unwrap_seeds).collect();

                checked += 1;
                let a = document_to_test_json(&plain_doc);
                let b = document_to_test_json(&seeded_doc);
                if a != b {
                    let name = tc["name"].as_str().unwrap_or("<unnamed>");
                    let key = format!("{fname}::{name}");
                    plain_doc.selection.clear();
                    seeded_doc.selection.clear();
                    let layers_agree =
                        document_to_test_json(&plain_doc) == document_to_test_json(&seeded_doc);
                    if KNOWN.contains(&key.as_str())
                        || (KNOWN_BY_SELECTION.contains(&key.as_str()) && layers_agree)
                    {
                        seen_known.push(key);
                    } else {
                        disagreements.push(key);
                    }
                }
            }
        }

        // Anti-vacuity: a walk that seeded nothing proves nothing, and would
        // read exactly like a clean tree.
        assert!(checked >= 20,
                "only {checked} case(s) were container-seeded -- below the floor. \
                 A transform that silently applies to nothing reports no \
                 disagreements, which is indistinguishable from agreement.");

        // A KNOWN row that stopped disagreeing is a row that must go -- the
        // same expiry discipline the exemption ledgers carry, so a fix cannot
        // leave a stale question behind.
        let vanished: Vec<&str> = KNOWN.iter().chain(KNOWN_BY_SELECTION)
            .filter(|k| !seen_known.iter().any(|s| s == *k))
            .copied()
            .collect();
        assert!(vanished.is_empty(),
                "{} known disagreement(s) no longer disagree -- delete the rows: {:?}",
                vanished.len(), vanished);

        assert!(disagreements.is_empty(),
                "{} NEW container-seeded disagreement(s) out of {checked} \
                 seeded ({} known) -- an operation answered differently for a \
                 group than for its sole member, which is the shape all eight \
                 of the 2026-07-29 defects wore:\n  {}",
                disagreements.len(), seen_known.len(), disagreements.join("\n  "));
    }

    /// THE TYPE TOKEN IS DERIVED FROM THE ELEMENT, NOT FROM ITS TAG.
    ///
    /// `test_fixtures/view_state/element_type_tokens.json` is the single
    /// definition; the twin reader is `elementTypeTokensMatchTheSharedCorpus`
    /// in JasSwift/Tests/CrossLanguageTests.swift.
    ///
    /// It exists because the model used to carry a `circle` kind AND an
    /// `ellipse` kind, and the token was whichever tag the SVG had. That is
    /// provenance: `apply_scale` composes a matrix onto `common.transform` and
    /// never touches the radii, so a `circle` stayed typed `circle` while being
    /// drawn as an egg. JYH ruled 2026-07-30 that one round kind survives and
    /// `circle` becomes a DERIVED token.
    ///
    /// The decisive row is `[0, 1]`: an `<ellipse rx=20 ry=20>` and a
    /// `<circle r=20>` are the same shape, so they must answer the same token.
    /// Under the old tag-based rule they did not.
    #[test]
    fn element_type_tokens_match_the_shared_corpus() {
        use crate::algorithms::layers_filter::type_value;

        let raw = read_fixture("view_state/element_type_tokens.json");
        let spec: serde_json::Value = serde_json::from_str(&raw)
            .expect("element_type_tokens.json is not valid JSON");
        let setup = spec["setup_svg"].as_str().expect("no `setup_svg`");
        let doc = svg_to_document(&read_fixture(&format!("svg/{setup}")));

        let rows = spec["rows"].as_array().expect("no `rows`");
        let min = spec["min_rows"].as_u64().expect("no `min_rows`") as usize;
        // Anti-vacuity declared BY THE DATA, so the floor cannot drift out of
        // step with the corpus it guards.
        assert_eq!(rows.len(), min,
                   "walked {} row(s) against a declared floor of {}", rows.len(), min);

        for row in rows {
            let path: Vec<usize> = row["path"].as_array().unwrap()
                .iter().map(|n| n.as_u64().unwrap() as usize).collect();
            let want = row["token"].as_str().unwrap();
            let why = row["why"].as_str().unwrap_or("");
            let elem = doc.get_element(&path)
                .unwrap_or_else(|| panic!("no element at {path:?}"));
            assert_eq!(type_value(elem), want,
                       "type token at {path:?} should be {want:?} -- {why}");
        }
    }

    /// `<circle>` SURVIVES A ROUND TRIP even though the model no longer has a
    /// circle kind: the writer re-derives the tag from the radii AS THEY WILL
    /// BE PRINTED.
    ///
    /// The mirror is pinned too, and it is a REWRITE we accept rather than a
    /// property we achieved: an `<ellipse rx=20 ry=20>` comes back out as
    /// `<circle>`. Someone who authored that ellipse deliberately will see it
    /// change. That is the price of one kind, recorded here so it is a decision
    /// and not a surprise.
    ///
    /// THE SECOND HALF, added after the render-path audit, is the SUB-PRECISION
    /// case: the tag used to be decided by an exact `rx == ry` while the
    /// coordinates were printed at four decimals, so radii differing below the
    /// printed precision were written as `<ellipse rx="20" ry="20">` -- a file
    /// that reopens EXACTLY round. The tag flipped to `<circle>` on the very
    /// next save and the derived type token flipped with it. The twin is
    /// `roundEllipsesSerializeAsCircleAndSquashedOnesDoNot` in
    /// JasSwift/Tests/CrossLanguageTests.swift, over the same two fixtures.
    #[test]
    fn round_ellipses_serialize_as_circle_and_squashed_ones_do_not() {
        use crate::algorithms::layers_filter::type_value;

        let doc = svg_to_document(&read_fixture("svg/circle_ellipse_mix.svg"));
        let out = document_to_svg(&doc);
        assert_eq!(out.matches("<circle").count(), 2,
                   "both round shapes should emit <circle>; got:\n{out}");
        assert_eq!(out.matches("<ellipse").count(), 1,
                   "only the rx != ry shape should emit <ellipse>; got:\n{out}");
        // And the re-read is stable -- a second trip must not oscillate.
        assert_eq!(document_to_svg(&svg_to_document(&out)), out,
                   "svg -> doc -> svg is not idempotent");

        // THE TAG DESCRIBES WHAT WAS PRINTED. Hand-derived expectations for
        // `svg/ellipse_radii_below_print_precision.svg` (pt = px * 0.75, and
        // the writer prints px at four decimals):
        //   [0, 0] rx=20.00001px ry=20.00002px. The radii differ, but both
        //          print "20.0000" -> "20". Written as an <ellipse> the file
        //          would say rx == ry and reopen round, so the tag must be
        //          <circle> from the start.
        //   [0, 1] rx=20px ry=20.0002px. That difference IS printed, so this
        //          one stays an <ellipse> on every trip -- the guard against
        //          a fix that rounds harder than the writer does.
        let sub = svg_to_document(
            &read_fixture("svg/ellipse_radii_below_print_precision.svg"));
        let out1 = document_to_svg(&sub);
        assert_eq!(out1.matches("<circle").count(), 1,
                   "radii differing below the printed precision must be \
                    written as <circle>; got:\n{out1}");
        assert_eq!(out1.matches("<ellipse").count(), 1,
                   "radii differing above the printed precision must stay \
                    <ellipse>; got:\n{out1}");

        // svg -> doc -> svg -> doc: what was written reads back as what was
        // written, and the type token agrees with the tag.
        let sub1 = svg_to_document(&out1);
        assert_eq!(type_value(sub1.get_element(&vec![0, 0]).unwrap()), "circle",
                   "the <circle> we wrote must read back as a round ellipse");
        assert_eq!(type_value(sub1.get_element(&vec![0, 1]).unwrap()), "ellipse",
                   "the <ellipse> we wrote must read back squashed");

        // ... and the next save does not move, in tag or in token.
        let out2 = document_to_svg(&sub1);
        assert_eq!(out2, out1,
                   "the tag is not stable across save-and-reopen:\n{out1}\n{out2}");
        let sub2 = svg_to_document(&out2);
        assert_eq!(type_value(sub2.get_element(&vec![0, 0]).unwrap()), "circle",
                   "type token flipped on the second trip");
        assert_eq!(type_value(sub2.get_element(&vec![0, 1]).unwrap()), "ellipse",
                   "type token flipped on the second trip");
    }

    /// THE LAYERS TYPE FILTER, driven from the shared corpus.
    ///
    /// `test_fixtures/view_state/layers_type_filter.json` is the single
    /// definition of this algorithm; the twin reader is
    /// `layersTypeFilterMatchesTheSharedCorpus` in
    /// JasSwift/Tests/CrossLanguageTests.swift.
    ///
    /// It exists because this filter had NO test on either side for months while
    /// the two ports disagreed: jas_dioxus derived each row's type by parsing its
    /// display label, so a NAMED element escaped the filter entirely. Per-port
    /// unit tests now pin each half, but two hand-written suites agree today and
    /// drift later — the corpus is what makes them answer to one source.
    ///
    /// The rows carry TYPES, not labels. A vector spelled as display names would
    /// re-enact the defect inside the corpus meant to prevent it.
    #[test]
    fn layers_type_filter_matches_the_shared_corpus() {
        use crate::algorithms::layers_filter::type_filter_keep;
        use std::collections::HashSet;

        let raw = read_fixture("view_state/layers_type_filter.json");
        let doc: serde_json::Value = serde_json::from_str(&raw)
            .expect("layers_type_filter.json is not valid JSON");

        let vectors = doc["vectors"].as_array().expect("no `vectors` array");
        let min = doc["min_vectors"].as_u64().expect("no `min_vectors`") as usize;
        // Anti-vacuity, EXACT rather than slack: a reader that walked zero
        // vectors asserts nothing and is indistinguishable from a clean run.
        // The floor is declared BY THE DATA, which is the shape
        // check_preservation_corpus.py established -- a floor the fixture states
        // about itself cannot drift out of step with it.
        assert_eq!(
            vectors.len(), min,
            "walked {} vector(s) against a declared floor of {}",
            vectors.len(), min
        );

        for v in vectors {
            let name = v["name"].as_str().unwrap_or("<unnamed>");
            let rows: Vec<(Vec<usize>, String)> = v["rows"].as_array()
                .unwrap_or_else(|| panic!("{name}: no `rows`"))
                .iter()
                .map(|r| (
                    r["path"].as_array().expect("row has no `path`").iter()
                        .map(|n| n.as_u64().expect("path entry not a number") as usize)
                        .collect(),
                    r["type"].as_str().expect("row has no `type`").to_string(),
                ))
                .collect();
            let hidden: HashSet<String> = v["hidden"].as_array()
                .unwrap_or_else(|| panic!("{name}: no `hidden`"))
                .iter()
                .map(|t| t.as_str().expect("hidden entry not a string").to_string())
                .collect();
            let mut want: Vec<Vec<usize>> = v["expected_keep"].as_array()
                .unwrap_or_else(|| panic!("{name}: no `expected_keep`"))
                .iter()
                .map(|p| p.as_array().expect("expected path not an array").iter()
                    .map(|n| n.as_u64().expect("path entry not a number") as usize)
                    .collect())
                .collect();
            want.sort();

            let keep = type_filter_keep(
                rows.iter().map(|(p, t)| (p.as_slice(), t.as_str())),
                &hidden,
            );
            let mut got: Vec<Vec<usize>> = keep.iter().cloned().collect();
            got.sort();

            assert_eq!(got, want, "vector `{name}`");

            // SCAFFOLDING vs CONTENT. A surviving row whose own type is hidden
            // is here only to reach a descendant -- carried, never matched, and
            // rendered dimmed (JYH, council 2026-07-30). Derived in the fixture
            // as `keep \ visible`, recomputed here, so the two cannot drift.
            let mut want_anc: Vec<Vec<usize>> = v["expected_ancestor_only"].as_array()
                .unwrap_or_else(|| panic!("{name}: no `expected_ancestor_only`"))
                .iter()
                .map(|p| p.as_array().expect("path not an array").iter()
                    .map(|n| n.as_u64().expect("path entry not a number") as usize)
                    .collect())
                .collect();
            want_anc.sort();
            let mut got_anc: Vec<Vec<usize>> = keep.iter()
                .filter(|k| rows.iter().any(|(p, t)| p == *k && hidden.contains(t.as_str())))
                .cloned()
                .collect();
            got_anc.sort();
            assert_eq!(got_anc, want_anc, "vector `{name}`: ancestor-only set");
        }
    }

    /// THE FILTER MENU — which declared item becomes which KIND of row, and what
    /// each kind does when clicked.
    ///
    /// Driven from the `menu` block of
    /// `test_fixtures/view_state/layers_type_filter.json`; the twin reader is
    /// `layersFilterMenuMatchesTheSharedCorpus` in
    /// JasSwift/Tests/CrossLanguageTests.swift.
    ///
    /// THE DEFECT IT CLOSES (shipped 2026-07-30, this port only).
    /// `render_layers_filter_dropdown` collected every item carrying a `label`
    /// and a `value` and never read its declared `type`, so the `All` row — an
    /// ACTION — rendered as a thirteenth checkbox. Clicking it checked the token
    /// `__all__`, which no element answers, so under CHECKED semantics the
    /// hidden set became the whole vocabulary and the tree went blank. JasSwift
    /// dispatched on the declared type from the day both were written, so the
    /// pair written together disagreed within hours: precisely what a shared
    /// vector is for.
    #[test]
    fn layers_filter_menu_matches_the_shared_corpus() {
        use crate::algorithms::layers_filter::{
            checked_after_action, hidden_from_checked, menu_rows, type_filter_keep,
            MenuRowKind,
        };
        use std::collections::HashSet;

        let raw = read_fixture("view_state/layers_type_filter.json");
        let doc: serde_json::Value = serde_json::from_str(&raw)
            .expect("layers_type_filter.json is not valid JSON");
        let menu = &doc["menu"];

        let items = menu["items"].as_array().expect("no `menu.items`");
        // Anti-vacuity declared BY THE DATA, exact rather than slack.
        assert_eq!(
            items.len(),
            menu["min_items"].as_u64().expect("no `min_items`") as usize,
            "walked {} menu item(s) against the declared floor",
            items.len()
        );

        let rows = menu_rows(items);

        // (1) THE PARTITION. An action-typed item is NOT a type toggle, and an
        //     item that declares no type it recognises is neither.
        let got_toggles: Vec<&str> = rows.iter()
            .filter(|r| r.kind == MenuRowKind::Toggle)
            .map(|r| r.value.as_str())
            .collect();
        let want_toggles: Vec<&str> = menu["expected_toggle_values"].as_array()
            .expect("no `expected_toggle_values`")
            .iter().map(|v| v.as_str().expect("toggle value not a string"))
            .collect();
        assert_eq!(got_toggles, want_toggles,
                   "the toggle rows are not the declared toggle rows -- an \
                    action row rendered as a checkbox is the 2026-07-30 defect");

        let got_actions: Vec<(&str, &str, &str)> = rows.iter()
            .filter_map(|r| match &r.kind {
                MenuRowKind::Action(a) => Some((r.label.as_str(), r.value.as_str(), a.as_str())),
                MenuRowKind::Toggle => None,
            })
            .collect();
        let want_actions: Vec<(&str, &str, &str)> = menu["expected_action_rows"].as_array()
            .expect("no `expected_action_rows`")
            .iter()
            .map(|v| (
                v["label"].as_str().expect("action row has no `label`"),
                v["value"].as_str().expect("action row has no `value`"),
                v["action"].as_str().expect("action row has no `action`"),
            ))
            .collect();
        assert_eq!(got_actions, want_actions,
                   "the action rows are not the declared action rows");

        let tree: Vec<(Vec<usize>, String)> = menu["tree"].as_array()
            .expect("no `menu.tree`")
            .iter()
            .map(|r| (
                r["path"].as_array().expect("tree row has no `path`").iter()
                    .map(|n| n.as_u64().expect("path entry not a number") as usize)
                    .collect(),
                r["type"].as_str().expect("tree row has no `type`").to_string(),
            ))
            .collect();
        let keep_of = |hidden: &HashSet<String>| {
            let mut got: Vec<Vec<usize>> = type_filter_keep(
                tree.iter().map(|(p, t)| (p.as_slice(), t.as_str())),
                hidden,
            ).into_iter().collect();
            got.sort();
            got
        };
        let paths_of = |key: &str, v: &serde_json::Value| -> Vec<Vec<usize>> {
            let mut out: Vec<Vec<usize>> = v[key].as_array()
                .unwrap_or_else(|| panic!("no `{key}`"))
                .iter()
                .map(|p| p.as_array().expect("path not an array").iter()
                    .map(|n| n.as_u64().expect("path entry not a number") as usize)
                    .collect())
                .collect();
            out.sort();
            out
        };

        // (2) INVOKING THE ACTION yields the everything-visible state.
        let vectors = menu["action_vectors"].as_array().expect("no `action_vectors`");
        assert_eq!(
            vectors.len(),
            menu["min_action_vectors"].as_u64().expect("no `min_action_vectors`") as usize,
            "walked {} action vector(s) against the declared floor",
            vectors.len()
        );
        for v in vectors {
            let name = v["name"].as_str().unwrap_or("<unnamed>");
            let action = v["action"].as_str().expect("vector has no `action`");
            let before: HashSet<String> = v["checked_before"].as_array()
                .unwrap_or_else(|| panic!("{name}: no `checked_before`"))
                .iter().map(|t| t.as_str().expect("not a string").to_string())
                .collect();

            let got = checked_after_action(action, &before);
            let effective = if v["expected_checked_after"].is_null() {
                assert!(got.is_none(),
                        "vector `{name}`: an action this port does not know must \
                         be REFUSED, not answered with a guess -- got {got:?}");
                before.clone()
            } else {
                let want: HashSet<String> = v["expected_checked_after"].as_array()
                    .expect("`expected_checked_after` is neither null nor an array")
                    .iter().map(|t| t.as_str().expect("not a string").to_string())
                    .collect();
                assert_eq!(got.as_ref(), Some(&want), "vector `{name}`: checked set after");
                want
            };

            let hidden = hidden_from_checked(&effective);
            let mut got_hidden: Vec<String> = hidden.iter().cloned().collect();
            got_hidden.sort();
            let mut want_hidden: Vec<String> = v["expected_hidden_after"].as_array()
                .unwrap_or_else(|| panic!("{name}: no `expected_hidden_after`"))
                .iter().map(|t| t.as_str().expect("not a string").to_string())
                .collect();
            want_hidden.sort();
            assert_eq!(got_hidden, want_hidden, "vector `{name}`: hidden set after");

            assert_eq!(keep_of(&hidden), paths_of("expected_keep_after", v),
                       "vector `{name}`: the tree after the click");
        }

        // (3) THE REGRESSION ITSELF, as the blank tree it produced.
        let d = &menu["defect_if_the_action_row_were_a_toggle"];
        let checked: HashSet<String> = d["checked"].as_array()
            .expect("no `defect...checked`")
            .iter().map(|t| t.as_str().expect("not a string").to_string())
            .collect();
        let hidden = hidden_from_checked(&checked);
        assert_eq!(
            hidden.len(),
            d["expected_hidden_count"].as_u64().expect("no `expected_hidden_count`") as usize,
            "checking a token no element answers must hide the WHOLE vocabulary"
        );
        assert_eq!(keep_of(&hidden), paths_of("expected_keep", d),
                   "the defect's blank tree is not what the fixture records");
    }

    // Runs test_fixtures/paragraph_apply/text_anchor.json — the Paragraph panel
    // writing the POINT-TEXT anchor (council 2026-10-01, O25). Mirrored by
    // JasSwift ParagraphAnchorCorpusTests; the corpus's `_doc` states the law.
    #[test]
    fn paragraph_apply_text_anchor_corpus() {
        use crate::geometry::element::Element;
        use crate::document::document::ElementSelection;
        use crate::interpreter::paragraph_host::{apply_to_selection, ParagraphPanelState};
        let raw = read_fixture("paragraph_apply/text_anchor.json");
        let corpus: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let setup = svg_to_document(corpus["setup_svg"].as_str().unwrap());
        // The setup is a PRECONDITION, refused by name rather than let read as
        // an anchor law that happened to hold on the wrong kinds of element.
        let kinds: Vec<&str> = setup.layers[0].children().unwrap().iter().map(|e| match &**e {
            Element::Text(t) if t.is_area_text() => "area",
            Element::Text(_) => "point",
            Element::TextPath(_) => "path",
            _ => "other",
        }).collect();
        assert_eq!(kinds, ["point", "point", "area", "path", "point"],
                   "paragraph_apply setup does not load as the corpus describes");
        let mut ran = 0usize;
        for vec in corpus["vectors"].as_array().unwrap() {
            let name = vec["name"].as_str().unwrap();
            let mut doc = setup.clone();
            doc.selection = vec["select"].as_array().unwrap().iter()
                .map(|i| ElementSelection::all(vec![0, i.as_u64().unwrap() as usize]))
                .collect();
            let mut model = Model::new(doc, None);
            let mut pp = ParagraphPanelState::default();
            for (k, v) in vec["panel"].as_object().unwrap() {
                pp.set_field(k, v);
            }
            apply_to_selection(&mut model, &pp);
            let got: Vec<serde_json::Value> = model.document().layers[0].children().unwrap()
                .iter().map(|e| match &**e {
                    Element::Text(t) => serde_json::json!(t.text_anchor),
                    _ => serde_json::Value::Null,
                }).collect();
            assert_eq!(serde_json::Value::Array(got), vec["expected"],
                       "paragraph_apply text_anchor '{}'", name);
            ran += 1;
        }
        assert!(ran >= 5, "paragraph_apply corpus ran only {} vectors", ran);
    }

    #[test]
    fn paragraph_apply_single_field_write_corpus() {
        use crate::document::document::ElementSelection;
        use crate::geometry::element::Element;
        use crate::interpreter::paragraph_host::{
            apply_field, apply_to_selection, live_values, ParagraphPanelState, PARAGRAPH_PANEL,
        };
        use crate::interpreter::state_store::StateStore;

        let raw = read_fixture("paragraph_apply/single_field_write.json");
        let corpus: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let wrapper_json = |tspans: &[crate::geometry::tspan::Tspan]| -> serde_json::Value {
            let w = tspans.iter().find(|t| t.jas_role.as_deref() == Some("paragraph"))
                .expect("expected paragraph wrapper");
            let mut m = serde_json::Map::new();
            if let Some(ref v) = w.text_align { m.insert("text_align".into(), serde_json::json!(v)); }
            if let Some(ref v) = w.text_align_last { m.insert("text_align_last".into(), serde_json::json!(v)); }
            if let Some(v) = w.text_indent { m.insert("text_indent".into(), serde_json::json!(v)); }
            if let Some(v) = w.jas_left_indent { m.insert("jas_left_indent".into(), serde_json::json!(v)); }
            if let Some(v) = w.jas_right_indent { m.insert("jas_right_indent".into(), serde_json::json!(v)); }
            if let Some(v) = w.jas_space_before { m.insert("jas_space_before".into(), serde_json::json!(v)); }
            if let Some(v) = w.jas_space_after { m.insert("jas_space_after".into(), serde_json::json!(v)); }
            if let Some(v) = w.jas_hyphenate { m.insert("jas_hyphenate".into(), serde_json::json!(v)); }
            if let Some(v) = w.jas_hanging_punctuation { m.insert("jas_hanging_punctuation".into(), serde_json::json!(v)); }
            if let Some(ref v) = w.jas_list_style { m.insert("jas_list_style".into(), serde_json::json!(v)); }
            serde_json::Value::Object(m)
        };

        let mut ran = 0usize;
        for vec in corpus["vectors"].as_array().unwrap() {
            let name = vec["name"].as_str().unwrap();
            let mut doc = svg_to_document(vec["svg"].as_str().unwrap());
            doc.selection = vec["select"].as_array().unwrap().iter()
                .map(|i| ElementSelection::all(vec![0, i.as_u64().unwrap() as usize]))
                .collect();
            let mut model = Model::new(doc, None);
            let mut store = StateStore::new();
            store.init_panel(PARAGRAPH_PANEL, std::collections::HashMap::new());
            if let Some(seed) = vec.get("seed_panel").and_then(|v| v.as_object()) {
                for (k, v) in seed {
                    store.set_panel(PARAGRAPH_PANEL, k, v.clone());
                }
            }
            if let Some(lb) = vec.get("expect_live_before").and_then(|v| v.as_object()) {
                let lv = live_values(model.document());
                for (k, want) in lb {
                    assert_eq!(lv.get(k), Some(want), "{name} live_before[{k}]");
                }
            }
            for step in vec["writes"].as_array().unwrap() {
                if step.get("reset").and_then(|v| v.as_bool()).unwrap_or(false) {
                    apply_to_selection(&mut model, &ParagraphPanelState::default());
                } else {
                    let field = step["field"].as_str().unwrap();
                    store.set_panel(PARAGRAPH_PANEL, field, step["value"].clone());
                    apply_field(&mut model, &store, field);
                }
            }
            if let Some(la) = vec.get("expect_live_after").and_then(|v| v.as_object()) {
                let lv = live_values(model.document());
                for (k, want) in la {
                    assert_eq!(lv.get(k), Some(want), "{name} live_after[{k}]");
                }
            }
            let children = model.document().layers[0].children().unwrap();
            for (idx, exp) in vec["expect_elements"].as_array().unwrap().iter().enumerate() {
                match &*children[idx] {
                    Element::Text(t) => {
                        if let Some(want_a) = exp.get("text_anchor").and_then(|v| v.as_str()) {
                            assert_eq!(t.text_anchor, want_a, "{name}[{idx}] text_anchor");
                        }
                        assert_eq!(wrapper_json(&t.tspans), exp["wrapper"], "{name}[{idx}] wrapper");
                    }
                    Element::TextPath(tp) => {
                        assert_eq!(wrapper_json(&tp.tspans), exp["wrapper"], "{name}[{idx}] wrapper");
                    }
                    other => panic!("{name}[{idx}]: expected Text/TextPath, got {other:?}"),
                }
            }
            if let Some(want_steps) = vec.get("expect_undo_steps").and_then(|v| v.as_u64()) {
                let mut undo_steps = 0u64;
                while model.can_undo() {
                    model.undo();
                    undo_steps += 1;
                }
                assert_eq!(undo_steps, want_steps, "{name} undo_steps");
            }
            ran += 1;
        }
        assert!(ran >= 26, "single_field_write corpus ran only {} vectors", ran);
    }

    // Runs test_fixtures/text_bounds/point_text_widths.json — point-text bounds
    // width is the widest line's measured width, bit for bit (row 414).
    // Mirrored by JasSwift `pointTextBoundsWidthIsTheWidestLineBitForBit` and
    // the reference's `test_point_text_bounds_width_is_the_widest_line_bit_for_bit`.
    #[test]
    fn point_text_bounds_width_is_the_widest_line_bit_for_bit() {
        use crate::geometry::element::{CommonProps, Element, TextElem};
        let raw = read_fixture("text_bounds/point_text_widths.json");
        let fx: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let contents: Vec<&str> = fx["contents"].as_array().unwrap()
            .iter().map(|v| v.as_str().unwrap()).collect();
        let xs: Vec<f64> = fx["x"].as_array().unwrap()
            .iter().map(|v| v.as_f64().unwrap()).collect();
        let sizes: Vec<f64> = fx["font_size"].as_array().unwrap()
            .iter().map(|v| v.as_f64().unwrap()).collect();
        let anchors: Vec<&str> = fx["text_anchor"].as_array().unwrap()
            .iter().map(|v| v.as_str().unwrap()).collect();
        let y = fx["y"].as_f64().unwrap();
        let combinations = fx["combinations"].as_u64().unwrap() as usize;
        let mut loaded = 0usize;
        let mut cases = 0usize;
        for &c in &contents {
            let lines: Vec<&str> = if c.is_empty() {
                vec![""]
            } else {
                c.split('\n').collect()
            };
            for &x in &xs {
                for &size in &sizes {
                    for &anchor in &anchors {
                        let mut te = TextElem::from_string(
                            x,
                            y,
                            c,
                            "sans-serif",
                            size,
                            "normal",
                            "normal",
                            "none",
                            0.0,
                            0.0,
                            None,
                            None,
                            CommonProps::default(),
                        );
                        te.text_anchor = anchor.to_string();
                        let measure = crate::text_measure::face_measurer(&crate::algorithms::text_runs::element_face(&te));
                        let wmax = lines.iter().map(|l| measure(l)).fold(0.0_f64, f64::max);
                        let expected_left = x + te.anchor_shift(wmax);
                        let height = size + (lines.len() - 1) as f64 * (size * 120.0 / 100.0);
                        let (bx, by, bw, bh) = Element::Text(te).bounds();
                        cases += 1;
                        if (x + wmax) - x != wmax {
                            loaded += 1;
                        }
                        assert!(
                            bw == wmax,
                            "{c:?} x {x} size {size} anchor '{anchor}': width {bw}, widest line {wmax}"
                        );
                        assert!(
                            bx == expected_left,
                            "{c:?} x {x} anchor '{anchor}': left {bx}, expected {expected_left}"
                        );
                        assert!(
                            by == y && bh == height,
                            "{c:?} x {x} size {size} anchor '{anchor}': y/h ({by}, {bh}), expected ({y}, {})",
                            height
                        );
                    }
                }
            }
        }
        assert_eq!(
            cases, combinations,
            "ran {cases} of the fixture's {combinations} combinations"
        );
        assert!(
            loaded > 0,
            "no case in the grid separates (x + w) - x from w: the subject is not loaded"
        );
    }

    // Runs test_fixtures/text_bounds/styled_point_text_bounds.json — point-text
    // bounds for tracked, kerned, scaled, shifted, styled, uppercased, and
    // paragraph-indented text across Rust, Swift, and Python.
    #[test]
    fn styled_point_text_bounds_follow_the_law() {
        use crate::geometry::element::{CommonProps, Element, TextElem};
        use crate::geometry::svg::svg_to_document;
        let raw = read_fixture("text_bounds/styled_point_text_bounds.json");
        let fx: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let plain_cw = |size: f64| -> f64 {
            let te = TextElem::from_string(
                0.0, 0.0, "a", "Courier New", size, "normal", "normal", "none",
                0.0, 0.0, None, None, CommonProps::default(),
            );
            Element::Text(te).bounds().2
        };
        let (cw30, cw21, cw60) = (plain_cw(30.0), plain_cw(21.0), plain_cw(60.0));
        let cases = fx["cases"].as_array().unwrap();
        assert!(cases.len() >= 9);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\" width=\"400\" height=\"400\"><g>{}</g></svg>",
                c["svg"].as_str().unwrap()
            );
            let doc = svg_to_document(&svg);
            let Element::Text(te) = doc.layers[0].children().unwrap()[0].as_ref() else {
                panic!("{name}: expected Text element");
            };
            let (bx, by, bw, bh) = Element::Text(te.clone()).bounds();
            let want_l = c["left_base"].as_f64().unwrap() + c["left_cw30"].as_f64().unwrap() * cw30;
            let want_t = c["top"].as_f64().unwrap();
            let want_w = c["width_base"].as_f64().unwrap()
                + c["width_cw30"].as_f64().unwrap() * cw30
                + c["width_cw21"].as_f64().unwrap() * cw21
                + c["width_cw60"].as_f64().unwrap() * cw60;
            let want_h = c["height"].as_f64().unwrap();
            assert!((bx - want_l).abs() < 1e-4, "{name}: left {bx}, want {want_l}");
            assert!((by - want_t).abs() < 1e-4, "{name}: top {by}, want {want_t}");
            assert!((bw - want_w).abs() < 1e-4, "{name}: width {bw}, want {want_w}");
            assert!((bh - want_h).abs() < 1e-4, "{name}: height {bh}, want {want_h}");
        }
    }

    // Runs test_fixtures/text_bounds/letter_spacing_graphemes.json — letter-spacing
    // follows extended grapheme clusters (UAX #29), not Unicode scalars, across
    // point bounds, text_runs::plan, path_letter_widths, along_path, and area painted_box.
    #[test]
    fn letter_spacing_follows_grapheme_clusters() {
        use crate::algorithms::text_runs::{along_path, path_letter_widths, plan, RunFace};
        use crate::geometry::element::{Element, TextElem, TextPathElem};
        use crate::geometry::svg::svg_to_document;
        let raw = read_fixture("text_bounds/letter_spacing_graphemes.json");
        let fx: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let spacing_em = fx["spacing_em"].as_f64().unwrap();
        let font_size_svg = fx["font_size_svg"].as_str().unwrap();
        let of = |k: &str| fx[k].as_array().unwrap().clone();
        let cases = [of("cases"), of("cases_unicode_17")].concat();
        assert!(cases.len() >= 39);

        let load_text = |text: &str, ls: &str, anchor: &str| -> TextElem {
            let mut attrs = format!("x=\"16\" y=\"64\" font-family=\"Arial\" font-size=\"{font_size_svg}\"");
            if !ls.is_empty() { attrs.push_str(&format!(" letter-spacing=\"{ls}\"")); }
            if !anchor.is_empty() { attrs.push_str(&format!(" text-anchor=\"{anchor}\"")); }
            let svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\" width=\"400\" height=\"400\"><g><text {attrs}>{text}</text></g></svg>"
            );
            let doc = svg_to_document(&svg);
            let Element::Text(te) = doc.layers[0].children().unwrap()[0].as_ref() else {
                panic!("expected Text element");
            };
            te.clone()
        };

        let unit_measurer = |f: &RunFace| -> Option<Box<dyn Fn(&str) -> f64>> {
            let s = f.size;
            Some(Box::new(move |t: &str| t.chars().count() as f64 * s * 0.55))
        };
        let total_measurer = |f: &RunFace| -> Box<dyn Fn(&str) -> f64> {
            unit_measurer(f).unwrap()
        };

        for c in &cases {
            let name = c["name"].as_str().unwrap();
            let text = c["text"].as_str().unwrap();
            let want_spacings = c["expected_spacings"].as_f64().unwrap();
            let ls_attr = format!("{spacing_em}em");

            let plain = load_text(text, "", "");
            let zero = load_text(text, "0em", "");
            let spaced = load_text(text, &ls_attr, "");

            // 0-spacing control: bit-for-bit identical to unspaced.
            assert_eq!(
                Element::Text(zero.clone()).bounds(),
                Element::Text(plain.clone()).bounds(),
                "{name}: 0em must equal unspaced bit-for-bit"
            );

            let spacing_px = spacing_em * spaced.font_size;
            // The line unspaced, by the law that lays a spaced one out: letter by letter
            // (`letter_widths`). A plain line's box is measured whole, and the two part where
            // a real face makes one sign of three characters: Windows has the conjunct 29.3
            // wide whole and 51.9 letter by letter (queue row 703).
            let face = RunFace { family: &plain.font_family, size: plain.font_size, weight: &plain.font_weight, style: &plain.font_style };
            let laid_w: f64 = crate::algorithms::text_layout::letter_widths(text, &*crate::text_measure::face_measurer(&face)).iter().sum();
            let spaced_w = Element::Text(spaced.clone()).bounds().2;
            let got_spacings = (spaced_w - laid_w) / spacing_px;
            assert!(
                (got_spacings - want_spacings).abs() < 1e-6,
                "{name}: bounds spacings={got_spacings}, want {want_spacings} (laid_w={laid_w}, spaced_w={spaced_w})"
            );

            // Centred line's left shifts by half the added grapheme spacing.
            let mid_plain = load_text(text, "", "middle");
            let mid_spaced = load_text(text, &ls_attr, "middle");
            let want_shift = -0.5 * want_spacings * spacing_px;
            let got_shift = Element::Text(mid_spaced.clone()).bounds().0 - (mid_plain.x - laid_w / 2.0);
            assert!(
                (got_shift - want_shift).abs() < 1e-6,
                "{name}: middle bounds shift={got_shift}, want {want_shift}"
            );

            // text_runs::plan (shared canvas & painter walk): middle-anchored run x shift.
            let plan_plain = plan(&mid_plain, &unit_measurer).unwrap();
            let plan_spaced = plan(&mid_spaced, &unit_measurer).unwrap();
            let plan_shift = plan_spaced.lines[0].runs[0].x - plan_plain.lines[0].runs[0].x;
            assert!(
                (plan_shift - want_shift).abs() < 1e-6,
                "{name}: text_runs::plan middle shift={plan_shift}, want {want_shift}"
            );

            // Type on a path: path_letter_widths and along_path advance match grapheme count.
            let make_tp = |ls: &str| TextPathElem {
                d: vec![
                    crate::geometry::element::PathCommand::MoveTo { x: 0.0, y: 0.0 },
                    crate::geometry::element::PathCommand::LineTo { x: 2000.0, y: 0.0 },
                ],
                start_offset: 0.0,
                tspans: plain.tspans.clone(),
                font_family: plain.font_family.clone(),
                font_size: plain.font_size,
                font_weight: plain.font_weight.clone(),
                font_style: plain.font_style.clone(),
                text_decoration: String::new(),
                letter_spacing: ls.into(),
                line_height: String::new(),
                kerning: String::new(),
                text_anchor: String::new(),
                horizontal_scale: String::new(),
                vertical_scale: String::new(),
                baseline_shift: String::new(),
                text_transform: String::new(),
                font_variant: String::new(),
                xml_lang: String::new(),
                aa_mode: String::new(),
                rotate: String::new(),
                fill: None,
                stroke: None,
                common: plain.common.clone(),
            };
            let tp_plain = make_tp("");
            let tp_spaced = make_tp(&ls_attr);
            let pw_plain: f64 = path_letter_widths(&tp_plain, &total_measurer).iter().map(|(w, after)| w + after).sum();
            let pw_spaced: f64 = path_letter_widths(&tp_spaced, &total_measurer).iter().map(|(w, after)| w + after).sum();
            let tp_spacings = (pw_spaced - pw_plain) / spacing_px;
            assert!(
                (tp_spacings - want_spacings).abs() < 1e-6,
                "{name}: path_letter_widths spacings={tp_spacings}, want {want_spacings}"
            );
            let ap_plain = along_path(&tp_plain, &unit_measurer).unwrap();
            let ap_spaced = along_path(&tp_spaced, &unit_measurer).unwrap();
            let last_end = |ls: &[crate::algorithms::text_runs::PathLetter<'_>]| {
                ls.last().map_or(0.0, |l| l.x + l.width / 2.0 + l.spacing)
            };
            let ap_spacings = (last_end(&ap_spaced) - last_end(&ap_plain)) / spacing_px;
            assert!(
                (ap_spacings - want_spacings).abs() < 1e-6,
                "{name}: along_path spacings={ap_spacings}, want {want_spacings}"
            );

            // Area text painted_box (geometry/element.rs): box wide enough for grapheme-spaced
            // line (laid_w + (want_spacings + 0.5) * spacing_px) must NOT wrap onto a second line
            // (whereas per-scalar spacing overflows when scalar_count > want_spacings).
            let wrap_w = laid_w + (want_spacings + 0.5) * spacing_px;
            let mut area_plain = plain.clone();
            area_plain.width = wrap_w;
            area_plain.height = 1.0;
            let mut area_spaced = spaced.clone();
            area_spaced.width = wrap_w;
            area_spaced.height = 1.0;
            let pb_plain = crate::geometry::element::painted_box(&Element::Text(area_plain)).unwrap();
            let pb_spaced = crate::geometry::element::painted_box(&Element::Text(area_spaced)).unwrap();
            assert!(
                (pb_spaced.3 - pb_plain.3).abs() < 1e-6,
                "{name}: area painted_box wrapped unexpectedly (plain_h={}, spaced_h={}, wrap_w={wrap_w})",
                pb_plain.3, pb_spaced.3
            );
        }
    }

    // Runs test_fixtures/text_bounds/virama_joined_clusters.json (Row 710, including 701 (c)):
    // Indic/Sinhala virama-joined clusters that the face shapes as one glyph are laid out,
    // drawn on a path, turned, underlined, and spaced as one piece, while unjoined virama
    // pairs (Tamil kka/tta/mpa, Sinhala ska/mpa) and ZWNJ pairs stay separate, and caret
    // boundaries (Row 708) stay pure UAX #29.
    #[test]
    fn virama_joined_clusters_corpus() {
        use crate::algorithms::text_layout::{cluster_end_indices, letter_widths};
        use crate::algorithms::text_runs::{along_path, layout_as_drawn, path_letter_widths, plan, RunFace};
        use crate::geometry::element::{Element, PathCommand, TextPathElem};
        use crate::geometry::tspan::Tspan;

        let raw = read_fixture("text_bounds/virama_joined_clusters.json");
        let fx: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let spacing_px = fx["spacing_px"].as_f64().unwrap();
        let cases = fx["cases"].as_array().unwrap();
        assert!(cases.len() >= 24);

        for c in cases {
            let name = c["name"].as_str().unwrap();
            let text = c["text"].as_str().unwrap();
            let uax: Vec<&str> = c["uax_clusters"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            let want_shaped: Vec<&str> = c["expected_shaped"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            let want_spacings = c["expected_spacings"].as_f64().unwrap();
            let whole_w = c["whole_width"].as_f64().unwrap();
            let table: std::collections::HashMap<String, f64> = c["widths"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
                .collect();

            let make_face_measurer = |t: std::collections::HashMap<String, f64>| -> Box<dyn Fn(&str) -> f64> {
                Box::new(move |s: &str| {
                    if let Some(&w) = t.get(s) {
                        return w;
                    }
                    s.chars().map(|ch| *t.get(&ch.to_string()).unwrap_or(&10.0)).sum()
                })
            };
            let face_m = make_face_measurer(table.clone());

            // 1. letter_widths sums to whole_width (exact on 3-cluster conjuncts) with no negative width.
            let ws = letter_widths(text, &*face_m);
            let ws_sum: f64 = ws.iter().sum();
            assert!(
                (ws_sum - whole_w).abs() < 1e-3,
                "{name}: sum(letter_widths)={ws_sum}, want {whole_w} (ws={ws:?})"
            );
            assert!(ws.iter().all(|&w| w >= -1e-6), "{name}: negative width in {ws:?}");

            // 2. Type on a path: along_path draws one PathLetter per shaped piece, spaced once.
            let make_tp = |ls: &str| TextPathElem {
                d: vec![
                    PathCommand::MoveTo { x: 0.0, y: 50.0 },
                    PathCommand::LineTo { x: 2000.0, y: 50.0 },
                ],
                start_offset: 0.0,
                tspans: vec![Tspan { content: text.to_string(), ..Default::default() }],
                font_family: "Arial".into(),
                font_size: 30.0,
                font_weight: "normal".into(),
                font_style: "normal".into(),
                text_decoration: "underline".into(),
                letter_spacing: ls.into(),
                line_height: String::new(),
                kerning: String::new(),
                text_anchor: String::new(),
                horizontal_scale: String::new(),
                vertical_scale: String::new(),
                baseline_shift: String::new(),
                text_transform: String::new(),
                font_variant: String::new(),
                xml_lang: String::new(),
                aa_mode: String::new(),
                rotate: String::new(),
                fill: None,
                stroke: None,
                common: Default::default(),
            };
            let ls_em = format!("{}em", spacing_px / 30.0);
            let tp_plain = make_tp("");
            let tp_spaced = make_tp(&ls_em);
            let t_clone = table.clone();
            let opt_m = move |_f: &RunFace| -> Option<Box<dyn Fn(&str) -> f64>> {
                Some(make_face_measurer(t_clone.clone()))
            };
            let t_clone2 = table.clone();
            let req_m = move |_f: &RunFace| -> Box<dyn Fn(&str) -> f64> {
                make_face_measurer(t_clone2.clone())
            };

            let ap_plain = along_path(&tp_plain, &opt_m).unwrap();
            let got_pieces: Vec<&str> = ap_plain.iter().map(|l| l.text.as_str()).collect();
            assert_eq!(got_pieces, want_shaped, "{name}: along_path pieces");

            let ap_spaced = along_path(&tp_spaced, &opt_m).unwrap();
            let last_end = |ls: &[crate::algorithms::text_runs::PathLetter<'_>]| {
                ls.last().map_or(0.0, |l| l.x + l.width / 2.0 + l.spacing)
            };
            let ap_spacings = (last_end(&ap_spaced) - last_end(&ap_plain)) / spacing_px;
            assert!(
                (ap_spacings - want_spacings).abs() < 1e-6,
                "{name}: along_path spacings={ap_spacings}, want {want_spacings}"
            );
            let pw_plain: f64 = path_letter_widths(&tp_plain, &req_m).iter().map(|(w, after)| w + after).sum();
            let pw_spaced: f64 = path_letter_widths(&tp_spaced, &req_m).iter().map(|(w, after)| w + after).sum();
            let pw_spacings = (pw_spaced - pw_plain) / spacing_px;
            assert!(
                (pw_spacings - want_spacings).abs() < 1e-6,
                "{name}: path_letter_widths spacings={pw_spacings}, want {want_spacings}"
            );

            // 3. Non-joining face control: with a linear measurer, along_path keeps all UAX #29 clusters.
            let linear_m = |_f: &RunFace| -> Option<Box<dyn Fn(&str) -> f64>> {
                Some(Box::new(|s: &str| s.chars().count() as f64 * 10.0))
            };
            let ap_linear = along_path(&tp_plain, &linear_m).unwrap();
            let got_linear: Vec<&str> = ap_linear.iter().map(|l| l.text.as_str()).collect();
            assert_eq!(got_linear, uax, "{name}: linear face must not join");

            // 4. Rotated text plan: one turned run and one underline piece per shaped letter.
            let rot_svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><text x=\"0\" y=\"0\" font-family=\"Arial\" font-size=\"40\" rotate=\"15\" text-decoration=\"underline\" letter-spacing=\"{ls_em}\">{text}</text></svg>"
            );
            let rot_doc = crate::geometry::svg::svg_to_document(&rot_svg);
            let Some(Element::Text(rotated)) = rot_doc.get_element(&vec![0, 0]).cloned() else {
                panic!("expected Text");
            };
            let rp = plan(&rotated, &opt_m).unwrap();
            let rot_pieces: Vec<&str> = rp.lines[0].runs.iter().map(|r| r.text.as_str()).collect();
            assert_eq!(rot_pieces, want_shaped, "{name}: rotated plan runs");
            assert_eq!(rp.decorations.len(), want_shaped.len(), "{name}: rotated decorations");

            // 5. Caret invariance (Row 708): layout_as_drawn keeps pure UAX #29 cluster_ends.
            let uax_ends = cluster_end_indices(text);
            assert_eq!(uax_ends.len(), uax.len(), "{name}: UAX cluster count");
            let lay = layout_as_drawn(&rotated, &req_m);
            assert_eq!(lay.cluster_ends, uax_ends, "{name}: caret cluster_ends moved");

            // 6. Scale invariance (Row 710): the same letters at a hundredth of their size
            // (and at 0.01 px, w / 3000) shape identically.
            let small_table = table.clone();
            let small_m = move |s: &str| {
                if let Some(&w) = small_table.get(s) {
                    return w / 3000.0;
                }
                s.chars()
                    .map(|c| {
                        let k = c.to_string();
                        small_table.get(&k).copied().unwrap_or(10.0) / 3000.0
                    })
                    .sum()
            };
            let got_small: Vec<&str> = crate::algorithms::text_layout::shaped_letters(text, &small_m)
                .into_iter()
                .map(|(_, s)| s)
                .collect();
            assert_eq!(got_small, want_shaped, "{name} at 0.01 px");
        }

        // 7. Styled-range cuts from the shared corpus (`cuts`): `spaced_ends` are scalar indices.
        let cuts = fx["cuts"].as_array().expect("cuts array");
        assert!(cuts.len() >= 5, "expected at least 5 cut cases");
        for cut in cuts {
            let cname = cut["name"].as_str().unwrap();
            let runs: Vec<&str> = cut["runs"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            let widths_obj = cut["widths"].as_object().unwrap();
            let mut tbl: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
            for (k, v) in widths_obj {
                tbl.insert(k.clone(), v.as_f64().unwrap());
            }
            let face = move |s: &str| tbl.get(s).copied().unwrap_or_else(|| 10.0 * s.chars().count() as f64);
            let m: &crate::algorithms::text_layout::Measurer<'_> = &face;
            let run_refs: Vec<(&str, &crate::algorithms::text_layout::Measurer<'_>)> =
                runs.iter().map(|&r| (r, m)).collect();
            let got = crate::algorithms::text_layout::shaped_spacing_after_runs(&run_refs, 6.0);
            let spaced_ends: std::collections::HashSet<usize> = cut["spaced_ends"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as usize)
                .collect();
            let total_scalars: usize = runs.iter().map(|r| r.chars().count()).sum();
            let want: Vec<f64> = (0..total_scalars)
                .map(|i| if spaced_ends.contains(&i) { 6.0 } else { 0.0 })
                .collect();
            assert_eq!(got, want, "cut {cname}: got {got:?}, want {want:?}");
        }
    }

    /// Every cut of a word into styled ranges, under a face that joins nothing,
    /// keeps the exact spacing count of the uncut whole text (including cut flags).
    #[test]
    fn shaped_spacing_after_runs_all_cuts_preserve_spacings() {
        use crate::algorithms::text_layout::{add_grapheme_spacing, shaped_spacing_after_runs, Measurer};

        let words = [
            "xe\u{0301}a b",
            "\u{1F1FA}\u{1F1F8}\u{1F1E8}\u{1F1E6}a",
            "\u{1F469}\u{200d}\u{1F467} x",
            "a\u{0301}\u{0302}\u{0303}b",
            "\u{0633}\u{0644}\u{064e}a",
            "ab c",
        ];
        let non_joining = |s: &str| 10.0 * s.chars().count() as f64;
        let m: &Measurer<'_> = &non_joining;
        let mut total_cuts = 0usize;
        for w in words {
            let chars: Vec<char> = w.chars().collect();
            let want: f64 = add_grapheme_spacing(w, vec![0.0; chars.len()], 1.0).into_iter().sum();
            for mask in 0..(1usize << (chars.len() - 1)) {
                let mut parts: Vec<String> = vec![String::new()];
                for (i, &ch) in chars.iter().enumerate() {
                    parts.last_mut().unwrap().push(ch);
                    if i + 1 < chars.len() && ((mask >> i) & 1) != 0 {
                        parts.push(String::new());
                    }
                }
                let refs: Vec<(&str, &Measurer<'_>)> = parts.iter().map(|p| (p.as_str(), m)).collect();
                let got: f64 = shaped_spacing_after_runs(&refs, 1.0).into_iter().sum();
                assert!(
                    (got - want).abs() < 1e-9,
                    "cut {parts:?}: got {got}, want {want}"
                );
                total_cuts += 1;
            }
        }
        assert_eq!(total_cuts, 96);
    }

    // Runs test_fixtures/brush_overrides/effective_brush.json — the effective
    // brush a canvas draws a brushed path with (row 410): master brush with
    // the element's `stroke_brush_overrides` object layered over it, shallow.
    // Mirrored by JasSwift `effectiveBrushCorpus`.
    #[test]
    fn effective_brush_corpus() {
        use crate::algorithms::brush_json::effective_brush;
        // Numbers compare BY VALUE (`30` == `30.0`), as the fixture's `_doc` requires.
        fn same(a: &serde_json::Value, b: &serde_json::Value) -> bool {
            match (a, b) {
                (serde_json::Value::Number(x), serde_json::Value::Number(y)) => {
                    x.as_f64() == y.as_f64()
                }
                (serde_json::Value::Array(x), serde_json::Value::Array(y)) => {
                    x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
                }
                (serde_json::Value::Object(x), serde_json::Value::Object(y)) => {
                    x.len() == y.len()
                        && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
                }
                _ => a == b,
            }
        }
        let raw = read_fixture("brush_overrides/effective_brush.json");
        let fx: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let cases = fx["cases"].as_array().expect("corpus has cases array");
        let count = fx["count"].as_u64().expect("corpus has count") as usize;
        assert_eq!(
            cases.len(),
            count,
            "the corpus holds {} cases, its count says {}",
            cases.len(),
            count
        );
        let mut loaded = 0usize;
        let mut failures = Vec::new();
        for c in cases {
            let name = c["name"].as_str().expect("case has name");
            let master = &c["master"];
            assert!(master.is_object(), "{name}: master must be an object");
            let expected = &c["expected"];
            assert!(expected.is_object(), "{name}: expected must be an object");
            let overrides_val = &c["overrides"];
            assert!(
                overrides_val.is_null() || overrides_val.is_string(),
                "{name}: overrides must be null or string"
            );
            let overrides = overrides_val.as_str();
            if !same(master, expected) {
                loaded += 1;
            }
            let got = effective_brush(master, overrides);
            if !same(&got, expected) {
                failures.push(format!(
                    "{name}: overrides {overrides:?} gave {got}, expected {expected}"
                ));
            }
        }
        assert!(
            loaded > 0,
            "no case's expected differs from its master: the corpus cannot tell a function that ignores its overrides"
        );
        assert!(
            failures.is_empty(),
            "{} of {} effective_brush cases failed:\n{}",
            failures.len(),
            cases.len(),
            failures.join("\n")
        );
    }
}
