import AppKit
import Testing
import Foundation
@testable import JasLib

/// Path to the shared test fixtures directory, relative to this source file.
private func fixturesPath() -> String {
    let thisFile = #filePath
    let testsDir = (thisFile as NSString).deletingLastPathComponent
    let jasSwiftDir = (testsDir as NSString).deletingLastPathComponent
    return (jasSwiftDir as NSString).appendingPathComponent("../test_fixtures")
}

/// Read a fixture file and return its contents.
private func readFixture(_ path: String) -> String {
    let full = (fixturesPath() as NSString).appendingPathComponent(path)
    let standardized = (full as NSString).standardizingPath
    guard let data = FileManager.default.contents(atPath: standardized),
          let str = String(data: data, encoding: .utf8) else {
        fatalError("Failed to read fixture: \(standardized)")
    }
    return str
}

/// Run a single SVG parse-equivalence test:
/// 1. Read the SVG file.
/// 2. Parse it into a Document.
/// 3. Serialize to canonical test JSON.
/// 4. Compare against the expected JSON file.
private func assertSvgParse(_ name: String) {
    let svg = readFixture("svg/\(name).svg")
    let expected = readFixture("expected/\(name).json").trimmingCharacters(in: .whitespacesAndNewlines)

    let doc = svgToDocument(svg)
    let actual = documentToTestJson(doc)

    if actual != expected {
        print("=== EXPECTED (\(name)) ===")
        print(expected)
        print("=== ACTUAL (\(name)) ===")
        print(actual)
    }
    #expect(actual == expected, "Cross-language test '\(name)' failed: canonical JSON mismatch")
}

// MARK: - SVG round-trip idempotence

private func assertSvgRoundtrip(_ name: String) {
    let svg = readFixture("svg/\(name).svg")
    let doc1 = svgToDocument(svg)
    let json1 = documentToTestJson(doc1)

    let svg2 = documentToSvg(doc1)
    let doc2 = svgToDocument(svg2)
    let json2 = documentToTestJson(doc2)

    if json1 != json2 {
        print("=== FIRST PARSE (\(name)) ===")
        print(json1)
        print("=== AFTER ROUND-TRIP (\(name)) ===")
        print(json2)
    }
    #expect(json1 == json2, "SVG round-trip '\(name)' failed")
}

@Test func svgRoundtripAllFixtures() {
    let names = [
        "line_basic", "rect_basic", "rect_with_stroke",
        "circle_basic", "ellipse_basic",
        "polyline_basic", "polygon_basic", "path_all_commands",
        "text_basic", "text_path_basic",
        "group_nested", "transform_translate", "transform_rotate",
        "multi_layer", "complex_document",
        // Tspan-bearing text fixtures (TSPAN.md): styled runs + xml:space
        // handling round-trip through the SVG codec. Mirrors the Rust
        // svg_roundtrip_all_fixtures registration.
        "text_with_tspans", "text_tspan_character_attrs", "text_xml_space_preserve", "text_path_with_tspans",
        // REFERENCE_GRAPH.md Phase 2a: live element SVG codec. A reference
        // round-trips as <use href="#id">; a compound as
        // <g data-jas-live="compound_shape" data-jas-operation="...">.
        // live_compound_id additionally carries the compound's own id.
        "live_reference", "live_compound", "live_compound_id",
        // Row 512: files written before and after the compound schema mark.
        "compound_old_files", "compound_own_transform",
        // Symbols P1: <defs> master + <use> instance round-trips through SVG
        // (SYMBOLS.md §5 / Fork S3) — defs masters import to symbols, not
        // layers, and re-export identically.
        "symbols_basic",
        // Symbols P4: the instance transform rides data-jas-instance-transform
        // on the <use> and round-trips through SVG distinct from the render
        // CTM (the <use transform> attr). (SYMBOLS.md §4 / Fork F2.)
        "reference_instance_transform",
        // A NAMED compound and a NAMED <use> reference survive the SVG
        // boundary: the name maps to inkscape:label. Mirrors the Rust
        // svg_roundtrip_all_fixtures registration.
        "live_named",
        // LOCKSVG: the WRITE side of `common.locked`. `assertSvgParse` pins
        // the reader; only a round trip can catch a writer arm that drops
        // `jas:locked`, because the reader would then read a file that never
        // carried it and agree with itself. Mirrors the Rust
        // svg_roundtrip_all_fixtures registration.
        "locked_layer_and_element", "locked_all_kinds",
        // A Line's width profile (`jas:width-points`) across the SVG
        // boundary. Mirrors the Rust registration.
        "line_width_profile",
        // STATUS-jas row 53(b): a layer's optional colour (`jas:layer-color`).
        "layer_color",
        "layers_hidden_and_not_for_print",
        // G1: paint arriving by CSS class re-exports as attributes and reads
        // back to the same document. Mirrors the Rust registration.
        "css_class_paint", "css_class_paint_inlined",
        "inherited_paint", "inherited_paint_inlined",
        "foreign_shapes", "foreign_shapes_plain", "foreign_text", "foreign_text_plain",
        "text_lines", "text_lines_placed", "text_area_height",
        "kept_looks", "kept_live", "foreign_hidden", "foreign_hidden_plain",
        "foreign_corners", "foreign_corners_plain",
    ]
    for name in names { assertSvgRoundtrip(name) }
}

// MARK: - SVG parse equivalence

@Test func svgParseLineBasic() { assertSvgParse("line_basic") }
@Test func svgParseRectBasic() { assertSvgParse("rect_basic") }
@Test func svgParseGradientFillAndStroke() { assertSvgParse("gradient_fill_and_stroke") }
@Test func svgParseGradientStandardImport() { assertSvgParse("gradient_standard_import") }
/// Drop every `jas:*-gradient` attribute: what an app that does not know the
/// `jas:` namespace reads.
private func withoutJasGradients(_ svg: String) -> String {
    svg.replacingOccurrences(of: #" jas:(fill|stroke)-gradient="[^"]*""#, with: "", options: .regularExpression)
}

/// I1b-2b, the twin of Rust's `…_is_saved_as_a_standard_one…` arms: a jas
/// gradient is ALSO written as a standard SVG gradient, so with the `jas:`
/// record stripped, re-importing gives back the angle and stops (linear, on a
/// stroked non-square rect) and the radius (radial, on a stroke). Tolerance
/// 1e-3 for the root's four-decimal viewBox, as the Rust arm explains.
/// A radius, an aspect ratio and both.
@Test func svgJasGradientIsSavedAsAStandardOne() {
    for (radius, aspectRatio) in [(70.0, 100.0), (100.0, 70.0), (80.0, 50.0)] {
        savedAsAStandardGradient(radius: radius, aspectRatio: aspectRatio)
    }
}

private func savedAsAStandardGradient(radius: Double, aspectRatio: Double) {
    let lin = Gradient(type: .linear, angle: 30, aspectRatio: 100, method: .classic, dither: false, strokeSubMode: .within,
                       stops: [GradientStop(color: "#ff0000", opacity: 100, location: 20),
                               GradientStop(color: "#0000ff", opacity: 40, location: 80)], nodes: [])
    let rad = Gradient(type: .radial, aspectRatio: aspectRatio,
                       stops: [GradientStop(color: "#00ff00", location: 0), GradientStop(color: "#ff00ff", location: 100)],
                       radius: radius)
    let a = Element.rect(Rect(x: 10, y: 20, width: 60, height: 30, fill: Fill(color: Color(r: 1, g: 0, b: 0)),
                              stroke: Stroke(color: .black, width: 6), fillGradient: lin))
    let b = Element.rect(Rect(x: 0, y: 80, width: 40, height: 20, fill: nil,
                              stroke: Stroke(color: .black, width: 2), strokeGradient: rad))
    let svg = documentToSvg(Document(layers: [Layer(children: [a, b])], artboards: []))
    #expect(svg.contains("<linearGradient id=\"jas-g1\""), "\(svg)")
    #expect(svg.contains("fill=\"url(#jas-g1) rgb(255,0,0)\""), "\(svg)")
    #expect(svg.contains("stroke=\"url(#jas-g2) rgb(0,0,0)\""), "\(svg)")
    let plain = withoutJasGradients(svg)
    #expect(!plain.contains("jas:fill-gradient"), "the control: the jas record is gone")
    let kids = svgToDocument(plain).layers.first?.children ?? []
    let g1 = kids.first?.fillGradient
    #expect(abs((g1?.angle ?? 0) - 30) < 1e-3, "angle \(String(describing: g1?.angle))")
    for want in lin.stops {
        let hit = g1?.stops.first { abs($0.location - want.location) < 1e-3 }
        #expect(hit != nil && hit!.color == want.color && abs(hit!.opacity - want.opacity) < 1e-3,
                "no stop at \(want.location) in \(String(describing: g1?.stops.map { $0.location }))")
    }
    let g2 = kids.count > 1 ? kids[1].strokeGradient : nil
    #expect(g2?.type == .radial && abs((g2?.radius ?? 0) - radius) < 1e-3 && abs((g2?.aspectRatio ?? 0) - aspectRatio) < 1e-3,
            "\(String(describing: g2))")
    let none = documentToSvg(Document(layers: [Layer(children: [.rect(Rect(x: 1, y: 2, width: 3, height: 4))])], artboards: []))
    #expect(!none.contains("Gradient") && !none.contains("url("), "the control: no gradient, no standard element")
}
/// I1b-2: when an element carries BOTH a `jas:` gradient and a standard
/// `url(#id)`, the jas attribute is the lossless record and wins (the twin of
/// Rust's `the_jas_gradient_attribute_wins_over_a_standard_url`).
@Test func svgJasGradientAttributeWinsOverAStandardUrl() {
    let jas = "{&quot;angle&quot;:90.0,&quot;aspect_ratio&quot;:100.0,&quot;dither&quot;:false,&quot;method&quot;:&quot;classic&quot;,&quot;nodes&quot;:[],&quot;stops&quot;:[{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:0.0,&quot;g&quot;:0.0,&quot;r&quot;:0.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:0.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0},{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:1.0,&quot;g&quot;:1.0,&quot;r&quot;:1.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:100.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0}],&quot;stroke_sub_mode&quot;:&quot;within&quot;,&quot;type&quot;:&quot;linear&quot;}"
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 96 96" width="96" height="96">
      <defs><linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient></defs>
      <g><rect jas:fill-gradient="\(jas)" x="0" y="0" width="96" height="96" fill="url(#g) rgb(0,0,0)"/></g></svg>
    """
    let g = svgToDocument(svg).layers.first?.children.first?.fillGradient
    #expect(g?.angle == 90, "the jas attribute's angle, not the url's: \(String(describing: g?.angle))")
}
/// The twin of Rust's `one_standard_gradient_on_same_sized_shapes_imports_as_one_gradient`
/// (flask STATUS §530): one `<linearGradient>` on same-sized shapes at
/// different places imports as ONE gradient; the remap's float noise is snapped.
@Test func svgOneStandardGradientOnSameSizedShapesImportsAsOneGradient() {
    let places: [(String, String)] = [("0", "0"), ("37.3", "11.1"), ("61.7", "52.9"), ("13.13", "70.07"), ("88.8", "3.3")]
    let rects = places.map { "<rect x=\"\($0.0)\" y=\"\($0.1)\" width=\"23.7\" height=\"11.9\" fill=\"url(#rb)\"/>" }.joined()
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 90" width="120" height="90">
      <defs><linearGradient id="rb" x1="0" y1="0" x2="1" y2="0">
        <stop offset="0" stop-color="rgb(255,0,0)"/><stop offset="1" stop-color="rgb(0,0,255)"/>
      </linearGradient></defs><g>\(rects)</g></svg>
    """
    var gradients: [Gradient?] = []
    for layer in svgToDocument(svg).layers {
        Element.layer(layer).forEachPaintable { gradients.append($0.fillGradient) }
    }
    #expect(gradients.count == 5)
    guard let first = gradients.first ?? nil else { Issue.record("no gradient"); return }
    for (i, g) in gradients.enumerated() {
        #expect(g == first, "shape \(i)'s gradient differs from shape 0's")
    }
}
/// I1b-3, the twin of Rust's `an_href_gradient_imports_as_its_inline_equivalent`:
/// an `href`'d standard gradient (Inkscape's shape) imports EXACTLY as the same
/// gradient written inline; the oracle is the inline form. And a cycle or a
/// dangling href imports with no gradient, without hanging.
private func hrefRectFillGradient(_ defs: String, _ fill: String = "g") -> Gradient? {
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200" height="100">
      <defs>\(defs)</defs><g><rect x="10" y="20" width="100" height="50" fill="url(#\(fill))"/></g></svg>
    """
    return svgToDocument(svg).layers.first?.children.first?.fillGradient
}
@Test func svgHrefGradientImportsAsItsInlineEquivalent() {
    let stops = ##"<stop offset="0.2" stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff" stop-opacity="0.5"/>"##
    let want = hrefRectFillGradient(##"<linearGradient id="g" x1="10" y1="0" x2="110" y2="0" gradientUnits="userSpaceOnUse">"## + stops + "</linearGradient>")
    #expect(want != nil, "the inline form imports a gradient")
    let cases: [(String, String)] = [
        ("xlink:href", ##"<linearGradient id="base">"## + stops + ##"</linearGradient><linearGradient id="g" xlink:href="#base" x1="10" y1="0" x2="110" y2="0" gradientUnits="userSpaceOnUse"/>"##),
        ("plain href (SVG 2)", ##"<linearGradient id="base">"## + stops + ##"</linearGradient><linearGradient id="g" href="#base" x1="10" y1="0" x2="110" y2="0" gradientUnits="userSpaceOnUse"/>"##),
        ("a two-hop chain", ##"<linearGradient id="base">"## + stops + ##"</linearGradient><linearGradient id="mid" xlink:href="#base" gradientUnits="userSpaceOnUse"/><linearGradient id="g" xlink:href="#mid" x1="10" y1="0" x2="110" y2="0"/>"##),
        ("attributes inherited, stops own", ##"<linearGradient id="base" x1="10" y1="0" x2="110" y2="0" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#00ff00"/><stop offset="1" stop-color="#00ff00"/></linearGradient><linearGradient id="g" xlink:href="#base">"## + stops + "</linearGradient>"),
    ]
    for (label, defs) in cases {
        #expect(hrefRectFillGradient(defs) == want, "\(label): the href form must import as the inline form")
    }
    let wantR = hrefRectFillGradient(##"<radialGradient id="g" cx="0.5" cy="0.5" r="0.25">"## + stops + "</radialGradient>")
    #expect(wantR?.type == .radial)
    #expect(hrefRectFillGradient(##"<linearGradient id="base">"## + stops + ##"</linearGradient><radialGradient id="g" xlink:href="#base" cx="0.5" cy="0.5" r="0.25"/>"##) == wantR,
            "a radial takes a linear's stops")
    #expect(hrefRectFillGradient(##"<linearGradient id="a" xlink:href="#b"/><linearGradient id="g" xlink:href="#a"/><linearGradient id="b" xlink:href="#g"/>"##) == nil)
    #expect(hrefRectFillGradient(##"<linearGradient id="g" xlink:href="#nowhere"/>"##) == nil)
}
/// I1b-1: a FREEFORM fill gradient survives this port's SVG round trip (the
/// twin of Rust's `a_freeform_fill_and_an_hsb_stroke_stop_survive_the_svg_round_trip`,
/// minus the hsb stop, which this port's hex colour cannot hold). Not in the SVG
/// corpus, because a freeform gradient takes the legacy path on Windows.
@Test func svgRoundTripKeepsAFreeformFillGradient() {
    let g = Gradient(type: .freeform, angle: 0, aspectRatio: 100, method: .points, dither: false,
                     strokeSubMode: .within, stops: [],
                     nodes: [GradientNode(x: 0.25, y: 0.5, color: "#ff8000", opacity: 80, spread: 30),
                             GradientNode(x: 0.75, y: 0.2, color: "#0000ff", opacity: 100, spread: 10)])
    let path = Element.path(Path(d: [.moveTo(0, 0), .lineTo(10, 10), .closePath],
                                 fill: Fill(color: .black), fillGradient: g, fillRule: .nonzero))
    let back = svgToDocument(documentToSvg(Document(layers: [Layer(children: [path])], artboards: [])))
    #expect(back.layers.first?.children.first?.fillGradient == g)
}
@Test func svgParseRectWithStroke() { assertSvgParse("rect_with_stroke") }
@Test func svgParseCircleBasic() { assertSvgParse("circle_basic") }
@Test func svgParseEllipseBasic() { assertSvgParse("ellipse_basic") }
@Test func svgParsePolylineBasic() { assertSvgParse("polyline_basic") }
@Test func svgParsePolygonBasic() { assertSvgParse("polygon_basic") }
@Test func svgParsePathAllCommands() { assertSvgParse("path_all_commands") }
@Test func svgParseTextBasic() { assertSvgParse("text_basic") }
@Test func svgParseTextPathBasic() { assertSvgParse("text_path_basic") }
@Test func svgParseTextWithTspans() { assertSvgParse("text_with_tspans") }
@Test func svgParseTextTspanCharacterAttrs() { assertSvgParse("text_tspan_character_attrs") }
@Test func svgParseTextXmlSpacePreserve() { assertSvgParse("text_xml_space_preserve") }
@Test func svgParseTextPathWithTspans() { assertSvgParse("text_path_with_tspans") }
@Test func svgParseGroupNested() { assertSvgParse("group_nested") }
@Test func svgParseTransformTranslate() { assertSvgParse("transform_translate") }
@Test func svgParseTransformRotate() { assertSvgParse("transform_rotate") }
@Test func svgParseMultiLayer() { assertSvgParse("multi_layer") }
@Test func svgParseComplexDocument() { assertSvgParse("complex_document") }
/// The SVG READ side of the live-element name, pinned against the shared
/// golden rather than only against itself: `<g data-jas-live=...
/// inkscape:label="hull">` and `<use ... inkscape:label="eye"/>` import with
/// those names, and so do the two named operands. Mirrors Rust's
/// svg_parse_live_named.
@Test func svgParseLiveNamed() { assertSvgParse("live_named") }
// G1 (council 2026-10-01): CSS class selectors and inline `style` at import.
// The attribute-only twin's golden is the derivation of the class document's
// expected import; both parse to that one golden. Mirrors the Rust arms.
@Test func svgParseCssClassPaintInlined() { assertSvgParse("css_class_paint_inlined") }
@Test func svgParseCssClassPaint() { assertSvgParse("css_class_paint") }
/// Row 541: paint a shape does not name is its group's, and a fill nobody
/// names is black. Mirrors the Rust arm.
@Test func svgParseInheritedPaint() {
    assertSvgParse("inherited_paint_inlined")
    assertSvgParse("inherited_paint")
}
/// Row 548: every shape and every word another program writes is in the import,
/// where and as large as any viewer draws it. Each twin is the same document
/// written as this app writes one. Mirrors the Rust arms.
@Test func svgParseForeignShapes() {
    assertSvgParse("foreign_shapes_plain")
    assertSvgParse("foreign_shapes")
}
@Test func svgParseForeignText() {
    assertSvgParse("foreign_text_plain")
    assertSvgParse("foreign_text")
}
/// Row 570: a shape drawn by name from a place the document does not keep, and a
/// text that only looks like this app's. Mirrors the Rust arm.
@Test func svgParseForeignCorners() {
    assertSvgParse("foreign_corners_plain")
    assertSvgParse("foreign_corners")
}
/// Row 587: a curve that carries on from the last, and an arc, are opened as the
/// curves they are. The pair is in no round trip: a file is written to four
/// decimals, and the curves of an arc have more. Mirrors the Rust arm.
@Test func svgParseForeignCurves() {
    assertSvgParse("foreign_curves_plain")
    assertSvgParse("foreign_curves")
}
/// Row 564: the file keeps everything, written byte for byte as the three
/// programs write it and read back to the same document. Mirrors the Rust arm.
@Test func aSavedFileKeepsWhatSvgHasNoShapeFor() {
    for name in ["kept_looks", "kept_live"] {
        assertSvgParse(name)
        let file = readFixture("svg/\(name).svg")
        #expect(documentToSvg(svgToDocument(file)) == file, "\(name).svg is written as it was read")
    }
    assertSvgParse("foreign_hidden")
    assertSvgParse("foreign_hidden_plain")
}
/// Row 556: a text box opens as high as it was saved, and one whose file does
/// not say gets room for its letters, accented or not. Mirrors the Rust arm.
@Test func aTextBoxKeepsItsHeight() {
    assertSvgParse("text_area_height")
    let heights = svgToDocument(readFixture("svg/text_area_height.svg")).layers[0].children.map(\.bounds.height)
    #expect(heights[0] == 150)
    #expect(heights.count == 4 && heights[1...].allSatisfy { abs($0 - 14.4) < 1e-9 }, "\(heights)")
}

/// Row 550: a text of several lines is saved with each line at its own place, as
/// every program draws it, and opens as the text it was. The `<text>`s of
/// text_lines_placed.svg are the bytes both ports write. Mirrors the Rust arm.
@Test func aTextOfSeveralLinesIsSavedLineByLine() {
    assertSvgParse("text_lines")
    assertSvgParse("text_lines_placed")
    func texts(_ svg: String) -> [String] {
        svg.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { $0.hasPrefix("<text") }
    }
    let got = texts(documentToSvg(svgToDocument(readFixture("svg/text_lines.svg"))))
    let want = texts(readFixture("svg/text_lines_placed.svg"))
    #expect(want.count == 15)
    #expect(got.count == want.count)
    for (g, w) in zip(got, want) { #expect(g == w) }
}
@Test func cssClassPaintGoldensAreOneDocument() {
    #expect(readFixture("expected/css_class_paint.json")
            == readFixture("expected/css_class_paint_inlined.json"))
}
/// LOCKSVG — the SEMANTIC lock vector, and the one the inherited-lock ruling
/// (transcripts/LAYER_STRUCTURE.md §13) needed to exist before it could be
/// gated at all: a LOCKED LAYER whose children carry no lock flag of their own
/// (inheritance, NOT materialization — the children stay `locked: false` in the
/// golden), plus a LOCKED ELEMENT inside an UNLOCKED layer. Until 2026-07-28
/// this port's Svg.swift contained ZERO occurrences of `locked`,
/// case-insensitive, so lock a layer, save, reopen and the protection was gone.
/// Mirrors Rust's svg_parse_locked_layer_and_element.
@Test func svgParseLockedLayerAndElement() { assertSvgParse("locked_layer_and_element") }
/// LOCKSVG — the WRITER-ARM CENSUS. One locked instance of every element kind
/// with an SVG read path (line, rect, circle, ellipse, polyline, polygon, path,
/// text, text-on-path, group, layer, <use> reference, compound shape), plus a
/// <defs> symbol master and a top-level bare <g> the importer PROMOTES to a
/// Layer — that promotion rebuilds the container field by field in this port,
/// which is exactly where the Swift copy-site omission class strikes. NOT
/// covered, stated rather than implied: `recorded` and `generated`, which
/// neither port can read back from SVG at all.
@Test func svgParseLockedAllKinds() { assertSvgParse("locked_all_kinds") }
/// The SVG READ side of a Line's width profile, pinned against the shared
/// golden that the Rust and reference readers also parse. Mirrors
/// `svg_parse_line_width_profile` in Rust.
@Test func svgParseLineWidthProfile() { assertSvgParse("line_width_profile") }

/// STATUS-jas row 53(b). Four layers: a colour, none (stays absent, never
/// synthesised), an uppercase colour (stored lowercase), and an unparsable
/// value (dropped, the layer kept). Mirrors Rust `svg_parse_layer_color` and
/// the reference's `test_svg_parse_layer_color`.
@Test func svgParseLayerColor() { assertSvgParse("layer_color") }
@Test func svgParseLayersHiddenAndNotForPrint() { assertSvgParse("layers_hidden_and_not_for_print") }
/// Unique-id invariant on import (REFERENCE_GRAPH.md §2.5): two rects share
/// id="dup"; after dedupe the first keeps it and the second has no id.
@Test func svgParseDupIdImport() { assertSvgParse("dup_id_import") }
/// The same §2.5 normalization, reaching INSIDE a live compound's operands —
/// operands are real elements carrying their own common.id, so they share the
/// one document-wide id space. Both directions are pinned: the operand whose
/// id repeats an earlier layer child is cleared, and the operand id that is
/// first-seen enters the seen set, so a later layer child repeating it is
/// cleared in turn.
@Test func svgParseDupIdCompoundOperand() { assertSvgParse("dup_id_compound_operand") }
/// REFERENCE_GRAPH.md Phase 2a: a <use href="#id"> imports as a live
/// reference (F-svg-use); the href minus '#' becomes the target.
@Test func svgParseLiveReference() { assertSvgParse("live_reference") }
/// REFERENCE_GRAPH.md Phase 2a: a <g data-jas-live="compound_shape"
/// data-jas-operation="..."> imports as a CompoundShape, not a Group.
@Test func svgParseLiveCompound() { assertSvgParse("live_compound") }
/// Row 512. A compound shape saved before the schema mark has the transform MAKE
/// copied onto its wrapper taken off again; one saved with the mark keeps its
/// own transform, name and paint.
@Test func svgParseCompoundOldFiles() { assertSvgParse("compound_old_files") }
@Test func svgParseCompoundOwnTransform() { assertSvgParse("compound_own_transform") }
/// REFERENCE_GRAPH.md §4: the compound's own id="..." attribute imports
/// into CompoundShape.id (name stays excluded for live elements).
@Test func svgParseLiveCompoundId() { assertSvgParse("live_compound_id") }
/// Symbols P1 (SYMBOLS.md §10): the <defs> master (id="m1") imports into
/// doc.symbols (NOT layers); the <use href="#m1" id="i1"> imports as a live
/// reference in the layer. The canonical JSON shows the `symbols` array + the
/// instance. All apps parse it to the identical canonical JSON.
@Test func svgParseSymbolsBasic() { assertSvgParse("symbols_basic") }
/// Symbols P4 (SYMBOLS.md §4 / Fork F2): a <use> carrying
/// data-jas-instance-transform="matrix(2,0,0,2,0,0)" imports as a reference
/// whose instance `transform` field (emitted as `instance_transform`) is
/// scale(2,2), while the render CTM (the `transform` key) stays null — the
/// two transforms are independent.
@Test func svgParseReferenceInstanceTransform() { assertSvgParse("reference_instance_transform") }

/// Pins the motivating equivalence bug (REFERENCE_GRAPH.md §4): import the
/// id-less live_compound.svg, stamp an id onto the compound via
/// Controller.assignId, and assert it lands. Before CompoundShape carried
/// an id, `Element.withId` was a no-op for `.live`, so a compound could
/// never become a reference target.
@Test func assignIdOnCompound() {
    let svg = readFixture("svg/live_compound.svg")
    let model = Model(document: svgToDocument(svg))
    let controller = Controller(model: model)
    // The compound is the sole child of the sole layer: path [0, 0].
    let path: ElementPath = [0, 0]
    #expect(model.document.getElement(path).id == nil)
    controller.assignId(path, id: "cmp1")
    #expect(model.document.getElement(path).id == "cmp1")
}

// MARK: - Dependency index cross-language pin (REFERENCE_GRAPH.md §3)

/// Read the shared input document fixture, build the dependency index,
/// serialize it, and assert byte-equality with the shared index fixture. Every
/// active port runs this same pair of fixtures; passing means Swift agrees on the
/// canonical index shape (deps/rdeps/dangling/cycles, operands among them).
@Test func dependencyIndexCrossLanguage() {
    // Parse the shared input document.
    let input = readFixture("expected/dependency_index_input.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let doc = testJsonToDocument(input)

    // Sanity: the parsed input must re-serialize to itself (the fixture is
    // canonical), so the index is computed over the same doc all apps see.
    #expect(documentToTestJson(doc) == input,
        "dependency_index_input.json is not canonical: parse->serialize changed it")

    // Build + serialize the index, compare with the expected fixture.
    let actual = dependencyIndexToTestJson(DependencyIndex.build(doc))
    let expected = readFixture("expected/dependency_index.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    if actual != expected {
        print("=== EXPECTED (dependency_index) ===")
        print(expected)
        print("=== ACTUAL (dependency_index) ===")
        print(actual)
    }
    #expect(actual == expected,
        "dependency_index cross-language test failed: canonical JSON mismatch")
}

/// Cross-language pin for the chain/diamond graph (REFERENCE_GRAPH.md §8
/// Phase 4a): read the shared input document, build the index, serialize it,
/// and assert byte-equality with the shared chain fixture. Exercises
/// multi-level topological ordering that the primary fixture cannot.
@Test func dependencyIndexChainCrossLanguage() {
    let input = readFixture("expected/dependency_index_chain_input.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let doc = testJsonToDocument(input)

    // Sanity: the parsed input must re-serialize to itself (it is canonical).
    #expect(documentToTestJson(doc) == input,
        "dependency_index_chain_input.json is not canonical: parse->serialize changed it")

    let actual = dependencyIndexToTestJson(DependencyIndex.build(doc))
    let expected = readFixture("expected/dependency_index_chain.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    if actual != expected {
        print("=== EXPECTED (dependency_index_chain) ===")
        print(expected)
        print("=== ACTUAL (dependency_index_chain) ===")
        print(actual)
    }
    #expect(actual == expected,
        "dependency_index_chain cross-language test failed: canonical JSON mismatch")
}

// MARK: - orphaned_references cross-language pin (REFERENCE_GRAPH.md)

/// Parse the shared input document, read the shared orphaned-references
/// fixture, and for each case assert that
/// `DependencyIndex.orphanedReferences(doc, delete_paths)` equals the expected
/// ids. All apps run this same pair of fixtures. The case array ORDER is part
/// of the contract — it is the file's order, identical across all apps.
@Test func orphanedReferencesCrossLanguage() throws {
    let input = readFixture("expected/dependency_index_input.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let doc = testJsonToDocument(input)

    let casesJson = readFixture("expected/orphaned_references.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let data = casesJson.data(using: .utf8)!
    let cases = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    for (i, tc) in cases.enumerated() {
        let deletePaths: [ElementPath] = (tc["delete_paths"] as! [[Any]]).map { path in
            path.map { corpusInt($0)! }
        }
        let expected = (tc["orphaned"] as! [Any]).map { $0 as! String }

        let actual = DependencyIndex.orphanedReferences(doc, deletePaths)
        #expect(actual == expected,
            "orphaned_references cross-language case \(i) (\(deletePaths)) mismatch: expected \(expected), got \(actual)")
    }
}

// MARK: - JSON round-trip (parse → serialize)

private func assertJsonRoundtrip(_ name: String) {
    let expected = readFixture("expected/\(name).json").trimmingCharacters(in: .whitespacesAndNewlines)
    let doc = testJsonToDocument(expected)
    let actual = documentToTestJson(doc)

    if actual != expected {
        print("=== EXPECTED (\(name)) ===")
        print(expected)
        print("=== ACTUAL (\(name)) ===")
        print(actual)
    }
    #expect(actual == expected, "JSON round-trip '\(name)' failed: canonical JSON mismatch")
}

@Test func jsonRoundtripAllExpected() {
    let names = [
        "line_basic", "rect_basic", "rect_with_stroke",
        "circle_basic", "ellipse_basic",
        "polyline_basic", "polygon_basic", "path_all_commands",
        "text_basic", "text_path_basic",
        "group_nested", "transform_translate", "transform_rotate",
        "multi_layer", "complex_document",
        // Tspan-bearing text fixtures (TSPAN.md): styled runs + xml:space
        // content round-trip through test_json. Mirrors the Rust
        // json_roundtrip_all_expected registration.
        "text_with_tspans", "text_tspan_character_attrs", "text_path_with_tspans", "text_xml_space_preserve",
        "element_ids",
        // REFERENCE_GRAPH.md Phase 1a: live element codec (compound now
        // emits `operation`; reference emits kind+target). live_compound_id
        // additionally carries the compound's own id (REFERENCE_GRAPH.md §4).
        "live_reference_roundtrip", "live_compound_roundtrip",
        "live_compound_id",
        // Row 512: files written before and after the compound schema mark.
        "compound_old_files", "compound_own_transform",
        // Symbols P1: the `symbols` array (a master) + the instance in layers
        // round-trips through test_json (SYMBOLS.md §10).
        "symbols_basic",
        // Symbols P4: a reference whose instance `transform` field is set (the
        // `instance_transform` key) round-trips through test_json distinct from
        // the render CTM (the `transform` key). (SYMBOLS.md §4 / Fork F2.)
        "reference_instance_transform",
        // CONCEPTS.md 3b: a Generated concept-instance (concept id + params)
        // round-trips through test_json byte-identically to the Rust-authored
        // golden — the cross-language pin for the generated kind. (It was a
        // one-sided pin until this wave: Rust's list did not carry it.)
        "generated_polygon",
        // ANY ELEMENT CARRIES A NAME, live kinds included (the name maps to
        // SVG inkscape:label). live_named names the compound AND the
        // reference AND both operands; live_named_recipe names the recorded
        // and generated kinds, which had no SVG read path until
        // 2026-12-18 (kept_live.svg holds both now). Mirrors the Rust
        // json_roundtrip_all_expected registration.
        "live_named", "live_named_recipe",
        // LOCKSVG: the two lock goldens pin the canonical-JSON lane too, so a
        // `locked` regression in test_json cannot hide behind the SVG lane
        // being the one under repair.
        "locked_layer_and_element", "locked_all_kinds",
        // A Line's width profile (`jas:width-points`) across the SVG
        // boundary. Mirrors the Rust registration.
        "line_width_profile",
        // STATUS-jas row 53(b): a layer's optional colour (`jas:layer-color`).
        "layer_color",
        "layers_hidden_and_not_for_print",
        // Row 564: what a file keeps beyond shape and paint.
        "kept_looks", "kept_live",
    ]
    for name in names { assertJsonRoundtrip(name) }
}

// MARK: - Binary round-trip

private func readFixtureData(_ path: String) -> Data {
    let full = (fixturesPath() as NSString).appendingPathComponent(path)
    let standardized = (full as NSString).standardizingPath
    guard let data = FileManager.default.contents(atPath: standardized) else {
        fatalError("Failed to read fixture: \(standardized)")
    }
    return data
}

@Test func binaryRoundtripAllExpected() {
    let names = [
        "line_basic", "rect_basic", "rect_with_stroke",
        "circle_basic", "ellipse_basic",
        "polyline_basic", "polygon_basic", "path_all_commands",
        "text_basic", "text_path_basic",
        "group_nested", "transform_translate", "transform_rotate",
        "multi_layer", "complex_document", "element_ids",
        // Tspan-bearing text fixtures (TSPAN.md): styled runs + xml:space
        // content round-trip through the binary codec (self-roundtrip only;
        // no Python-generated .bin exists for these). Mirrors the Rust
        // binary_roundtrip_all_expected registration.
        "text_with_tspans", "text_tspan_character_attrs", "text_path_with_tspans", "text_xml_space_preserve",
        // Live elements round-trip through binary (REFERENCE_GRAPH.md Phase 2b).
        // live_compound_id additionally carries the compound's own id (§4).
        "live_reference_roundtrip", "live_compound_roundtrip",
        "live_compound_id",
        // Row 512: files written before and after the compound schema mark.
        "compound_old_files", "compound_own_transform",
        // Symbols P1: the master store rides the trailing element array in the
        // binary document (SYMBOLS.md §5); JSON-compare round-trip.
        "symbols_basic",
        // Symbols P4: the instance transform packs at TAG_LIVE slot 9 and
        // round-trips through binary distinct from the render CTM (slot 4).
        // (SYMBOLS.md §4 / Fork F2.)
        "reference_instance_transform",
        // A live element's `name` rides the generic common block at tagLive
        // slot 5 like every other element's. Both fixtures name their live
        // elements, so a codec that packed nil there reds.
        "live_named", "live_named_recipe",
        // LOCKSVG: `common.locked` rides packCommon slot 1 and always did;
        // these two goldens make that a MEASUREMENT rather than an assumption,
        // on a document where the flag is actually true.
        "locked_layer_and_element", "locked_all_kinds",
        // A Line's width profile (`jas:width-points`) across the SVG
        // boundary. Mirrors the Rust registration.
        "line_width_profile",
        // STATUS-jas row 53(b): a layer's optional colour (`jas:layer-color`).
        "layer_color",
        "layers_hidden_and_not_for_print",
        // Row 564, and 565: `kept_looks` has artboards and their options.
        "kept_looks", "kept_live",
    ]
    for name in names {
        let expected = readFixture("expected/\(name).json").trimmingCharacters(in: .whitespacesAndNewlines)
        let doc = testJsonToDocument(expected)
        let binary = documentToBinary(doc)
        let doc2 = try! binaryToDocument(binary)
        let actual = documentToTestJson(doc2)
        #expect(actual == expected, "Binary round-trip '\(name)' failed")
    }
}

@Test func binaryReadPythonFixtures() {
    let names = [
        "line_basic", "rect_basic", "rect_with_stroke",
        "circle_basic", "ellipse_basic",
        "polyline_basic", "polygon_basic", "path_all_commands",
        "text_basic", "text_path_basic",
        "group_nested", "transform_translate", "transform_rotate",
        "multi_layer", "complex_document", "element_ids",
        // Cross-app byte pin: decode Python-generated live-element bytes
        // (REFERENCE_GRAPH.md Phase 2b) to the exact expected JSON.
        // live_compound_id.bin (108 bytes, Python-generated) pins the
        // compound's own id through the binary common block (§4).
        "live_reference_roundtrip", "live_compound_roundtrip",
        "live_compound_id",
        // Row 512: files written before and after the compound schema mark.
        "compound_old_files",
        // Row 587: work saved with S, T and A commands in it, in a path and in
        // a text on a path, opens with the curves they stand for.
        "foreign_curves",
        // Symbols P1: decode the Python-generated symbols_basic.bin (master
        // store + instance) to the exact expected JSON (SYMBOLS.md §5).
        "symbols_basic",
        // Symbols P4: a reference with a non-identity instance transform.
        "reference_instance_transform",
    ]
    for name in names {
        let binData = readFixtureData("expected/\(name).bin")
        let doc = try! binaryToDocument(binData)
        let actual = documentToTestJson(doc)
        let expected = readFixture("expected/\(name).json").trimmingCharacters(in: .whitespacesAndNewlines)
        expectDocsEqualAtWriterResolution(actual, expected, name)
    }
}

/// The resolution of the SVG writer, in decimal places: `Svg.swift::fmt`
/// quantizes lengths with `(v * 10000.0).rounded() / 10000.0`.
private let svgWriterDP = 4

/// Compare two canonical-JSON documents AT THE SVG WRITER'S RESOLUTION.
///
/// MIRRORS `cross_language_test.rs::assert_docs_equal_at_writer_resolution` —
/// the full reasoning lives there. In short: this test asserts *decoding the
/// Python-written binary yields the same document as parsing the source SVG*.
/// Binary is lossless `Double`; SVG stores px at 4dp. A 1pt stroke goes out as
/// `4/3 = 1.3333` and returns as `1.3333 × 0.75 = 0.999975` — the px grid, not a
/// defect, and R2 ruled FOR 4dp on lengths precisely because they SETTLE there.
///
/// Until R3 the oracle also printed 4dp, so both sides rendered `1.0` and this
/// held BY CONSTRUCTION, not by correctness. At 6dp it became false, and it
/// should be: asserting agreement below 1e-4 across a boundary the ruling calls
/// not exactly invertible asserts something already ruled untrue.
///
/// The allowance is deliberately narrow and is named here rather than left as a
/// bare epsilon. Everything that is not a number is compared EXACTLY.
private func expectDocsEqualAtWriterResolution(
    _ actual: String, _ expected: String, _ name: String
) {
    // Identical bytes is the common case and needs no parsing.
    if actual == expected { return }

    func quantize(_ v: Any) -> Any {
        if let n = v as? NSNumber {
            // Bools bridge to NSNumber; they must not be treated as numeric.
            if CFGetTypeID(n) == CFBooleanGetTypeID() { return v }
            let s = pow(10.0, Double(svgWriterDP))
            return NSNumber(value: (n.doubleValue * s).rounded() / s)
        }
        if let a = v as? [Any] { return a.map(quantize) }
        if let o = v as? [String: Any] { return o.mapValues(quantize) }
        return v
    }

    func canonical(_ s: String, _ side: String) -> String {
        guard let data = s.data(using: .utf8),
              let parsed = try? JSONSerialization.jsonObject(with: data) else {
            Issue.record("'\(name)': \(side) is not JSON")
            return s
        }
        let q = quantize(parsed)
        guard let out = try? JSONSerialization.data(
            withJSONObject: q, options: [.sortedKeys]),
              let text = String(data: out, encoding: .utf8) else {
            Issue.record("'\(name)': \(side) could not be re-serialised")
            return s
        }
        return text
    }

    #expect(
        canonical(actual, "actual") == canonical(expected, "expected"),
        """
        Python binary fixture '\(name)' disagrees with the SVG-parsed golden AT \
        THE SVG WRITER'S RESOLUTION (\(svgWriterDP) dp). A difference this large \
        is a real divergence, not the pt<->px grid: the lossy-boundary allowance \
        covers only differences below 1e-\(svgWriterDP).
          binary-decoded: \(actual)
          svg-parsed    : \(expected)
        """
    )
}

// MARK: - R3: the writer-resolution helper's own tests
//
// `expectDocsEqualAtWriterResolution` was written on a box with no Swift
// toolchain and had never been compiled, let alone exercised. Its author named
// the two places he could not check from there — whether the `CFBooleanGetTypeID`
// guard really keeps booleans out of the numeric path, and whether `.sortedKeys`
// behaves like the Rust `serde_json::Value` comparison it mirrors — and said
// that if either is wrong "the test passes or fails for the wrong reason".
//
// A green corpus does not answer either question, because the corpus contains
// no case that separates a right answer from a lucky one. These do.

/// The comparison must be able to FAIL. A helper that returns early on every
/// input is the empty-set instrument, and it would look exactly as green as a
/// correct one on a corpus that never disagrees.
@Test func writerResolutionComparisonCanStillFail() {
    withKnownIssue("a real divergence must be reported") {
        expectDocsEqualAtWriterResolution(
            #"{"x": 1.0}"#, #"{"x": 2.0}"#, "probe-real-divergence")
    }
}

/// THE BOOLEAN GUARD. If bools fell through to the numeric branch they would
/// quantize to 1.0 / 0.0, and `true` would then compare EQUAL to `1` — the
/// helper would silently stop distinguishing a flag from a number. The pair
/// below is the only shape that separates the guard working from it not
/// working: two documents that differ ONLY in bool-versus-number.
@Test func writerResolutionComparisonKeepsBooleansOutOfTheNumericPath() {
    withKnownIssue("true must not compare equal to 1") {
        expectDocsEqualAtWriterResolution(
            #"{"locked": true}"#, #"{"locked": 1}"#, "probe-bool-vs-one")
    }
    withKnownIssue("false must not compare equal to 0") {
        expectDocsEqualAtWriterResolution(
            #"{"locked": false}"#, #"{"locked": 0}"#, "probe-bool-vs-zero")
    }
    // And a bool that genuinely matches must still pass, so the guard is not
    // simply making every boolean document unequal.
    expectDocsEqualAtWriterResolution(
        #"{"locked": true, "v": false}"#, #"{"locked": true, "v": false}"#, "probe-bool-equal")
}

/// `.sortedKeys` normalises key order on BOTH sides, which is what makes this
/// helper equivalent to Rust's structural `Value == Value`. Pinned, because the
/// day it stops being order-insensitive it starts reporting divergences that
/// are not divergences.
@Test func writerResolutionComparisonIsInsensitiveToKeyOrder() {
    expectDocsEqualAtWriterResolution(
        #"{"a": 1.0, "b": 2.0, "z": {"p": 1.0, "q": 2.0}}"#,
        #"{"z": {"q": 2.0, "p": 1.0}, "b": 2.0, "a": 1.0}"#,
        "probe-key-order")
}

/// THE ALLOWANCE IS NARROW, in both directions. The px grid produces
/// differences around 2.5e-5 and those must be absorbed; anything at 1e-4 or
/// above is a real divergence and must red. Mirrors the mutation the Rust twin
/// was proven with, so the two ports' tolerances cannot drift apart silently.
@Test func writerResolutionComparisonAbsorbsThePxGridAndCatchesMore() {
    // 0.999975 vs 1.0 -- the exact pt<->px round trip R2 ruled on. Absorbed.
    expectDocsEqualAtWriterResolution(
        #"{"width": 0.999975}"#, #"{"width": 1.0}"#, "probe-px-grid")
    // 5e-4 -- twenty times larger, and above the writer's resolution. Caught.
    withKnownIssue("a 5e-4 divergence is larger than the px grid and must red") {
        expectDocsEqualAtWriterResolution(
            #"{"width": 1.0005}"#, #"{"width": 1.0}"#, "probe-above-grid")
    }
}

/// Non-numeric content is compared EXACTLY -- the allowance is for the lossy
/// pt<->px boundary only and must not leak into strings.
@Test func writerResolutionComparisonComparesStringsExactly() {
    withKnownIssue("differing strings must red") {
        expectDocsEqualAtWriterResolution(
            #"{"name": "a"}"#, #"{"name": "b"}"#, "probe-strings")
    }
}

/// v1 used a different positional layout (no generic name/id slots), so a
/// v2 reader must reject it rather than silently mis-parse. Mirrors
/// Python's `test_legacy_v1_rejected`: take a valid v2 blob, stamp its
/// version field back to 1, and assert the decode throws.
@Test func binaryLegacyV1Rejected() {
    var bytes = [UInt8](readFixtureData("expected/rect_basic.bin"))
    // Header layout: [magic 4B][version u16 LE][flags u16 LE]; version is bytes 4..5.
    bytes[4] = 1
    bytes[5] = 0
    #expect(throws: (any Error).self) {
        _ = try binaryToDocument(Data(bytes))
    }
}

// MARK: - Algorithm test vectors

private struct HitTestCase: Decodable {
    let name: String
    let function: String
    let args: [Double]
    let expected: Bool
}

// MARK: - Operation equivalence tests

private struct OpTestCase: Decodable {
    let name: String
    let setup_svg: String
    let ops: [[String: AnyDecodable]]
    let expected_json: String
}

/// Minimal wrapper for heterogeneous JSON values.
private struct AnyDecodable: Decodable {
    let value: Any

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let v = try? c.decode(Bool.self) { value = v }
        else if let v = try? c.decode(Double.self) { value = v }
        else if let v = try? c.decode(String.self) { value = v }
        else { value = NSNull() }
    }
}

private func applyOp(_ model: Model, _ controller: Controller, _ op: [String: AnyDecodable]) {
    let name = op["op"]!.value as! String
    switch name {
    case "select_rect":
        controller.selectRect(
            x: op["x"]!.value as! Double,
            y: op["y"]!.value as! Double,
            width: op["width"]!.value as! Double,
            height: op["height"]!.value as! Double,
            extend: corpusFlag(op["extend"]?.value))
    case "move_selection":
        controller.moveSelection(
            dx: op["dx"]!.value as! Double,
            dy: op["dy"]!.value as! Double)
    case "delete_selection":
        let newDoc = model.document.deleteSelection()
        model.setDocumentForTest(newDoc)
    case "snapshot":
        model.snapshot()
    case "undo":
        model.undo()
    case "redo":
        model.redo()
    default:
        Issue.record("Unknown op: \(name)")
    }
}

/// Apply one fixture op to `model` via `controller`. A thin shim over the
/// production dispatcher (OP_LOG.md §9, Increment 3b-B): both the cross-language
/// harness and the production effect path go through the SAME `opApply` module
/// and the SAME `recordOp` site, so this lift is behavior-preserving (the
/// operations fixtures stay byte-green) and `targets` is recorded identically on
/// both paths. Promoting the dispatcher out of the test target also hardened its
/// param parsing so production input can't crash. The `op` dictionary is the raw
/// fixture payload — `PrimitiveOp.params` carries the same dictionary, so a
/// recorded op replays by feeding `op.params` straight back here. Mirrors Rust's
/// `apply_op` shim over `op_apply`.
///
/// Because `opApply` now records the op into the open transaction itself (the
/// single `recordOp` site), the harness loops below no longer call `recordOp`
/// separately. The legacy `snapshot` op (history navigation) maps to `opApply`'s
/// commit-then-begin, matching Rust.
private func applyFixtureOp(_ model: Model, _ controller: Controller, _ op: [String: Any]) {
    assertOpResult(op, opApply(model, controller, op))
}

/// The S3 error-channel contract, asserted on every fixture op the harness
/// dispatches: an op carrying `expected_error` (the bare class name, e.g.
/// `"MissingTarget"`) must err with exactly that class; an op without it must
/// succeed (nil). Detail payloads (param names / ids) are diagnostics only —
/// the cross-language assertion is the class name string. Mirrors Rust's
/// `assert_op_result`.
private func assertOpResult(_ op: [String: Any], _ result: OpApplyError?) {
    let verb = (op["op"] as? String) ?? "<no-verb>"
    if let expected = op["expected_error"] as? String {
        if let err = result {
            #expect(err.className == expected,
                "op '\(verb)': expected error class \(expected), got \(err)")
        } else {
            Issue.record("op '\(verb)': expected error class \(expected), got success")
        }
    } else if let err = result {
        Issue.record("op '\(verb)' unexpectedly errored: \(err)")
    }
}

/// checkpoint_equivalence gate (OP_LOG.md §6): replay the committed-and-applied
/// prefix of the journal (`journal[0..<head]`) from the SAME setup SVG into a
/// fresh model and return its canonical JSON. The caller asserts this equals
/// the snapshot-path document, so the typed journal is proven to replay to the
/// same document the production undo/redo path produced. Mirrors Python's
/// `_replay_journal` / the Rust gate.
private func replayJournal(_ svg: String, _ journal: [Transaction], _ head: Int) -> String {
    let doc = svgToDocument(svg)
    let model = Model(document: doc)
    let controller = Controller(model: model)
    for txn in journal[0..<head] {
        for op in txn.ops {
            // S3 strengthening: journals only ever contain succeeded ops, so
            // every replayed op must succeed (an error here means an op that
            // was rejected at apply time somehow reached recordOp — a broken
            // err ⇔ skipped-before-recordOp invariant).
            let result = opApply(model, controller, op.params)
            #expect(result == nil,
                "journal replay: op '\(op.op)' errored (\(String(describing: result))) — journals only contain succeeded ops")
        }
    }
    return documentToTestJson(model.document)
}

private func runOperationFixture(_ fixture: String) throws {
    let json = readFixture("operations/\(fixture)")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    for tc in tests {
        let name = tc["name"] as! String
        let setupSvg = tc["setup_svg"] as! String
        let expectedFile = tc["expected_json"] as! String

        let svg = readFixture("svg/\(setupSvg)")
        let expected = readFixture("operations/\(expectedFile)").trimmingCharacters(in: .whitespacesAndNewlines)

        let doc = svgToDocument(svg)
        let model = Model(document: doc)
        let controller = Controller(model: model)

        // Two fixture shapes (OP_LOG.md §5): the journal-native `txns` form
        // (each transaction commits explicitly via beginTxn/commitTxn, then a
        // `history` directive of undo/redo positions the cursor; snapshot/undo/
        // redo are NOT ops here) and the legacy flat `ops` form (one implicit
        // outer transaction, so non-undoable ops like select_rect are captured
        // into the journal). `applyFixtureOp` now routes through the production
        // `opApply`, which records each op into the open transaction at its
        // single `recordOp` site (with `targets` populated for the three
        // replay-safe verbs) — so the loops no longer record separately.
        if let txns = tc["txns"] as? [[String: Any]] {
            for txn in txns {
                model.beginTxn()
                if let txnName = txn["name"] as? String {
                    model.nameTxn(txnName)
                }
                for op in (txn["ops"] as! [[String: Any]]) {
                    applyFixtureOp(model, controller, op)
                }
                model.commitTxn()
                // OP_LOG.md Increment 3a: a `label` on a transaction marks a
                // version point — labelVersion stamps it onto the committed
                // transaction so it serializes into the journal artifact.
                if let label = txn["label"] as? String {
                    model.labelVersion(label)
                }
            }
            for h in (tc["history"] as? [String] ?? []) {
                switch h {
                case "undo": model.undo()
                case "redo": model.redo()
                default: Issue.record("Unknown history directive: \(h)")
                }
            }
        } else if (tc["unbracketed"] as? Bool) == true {
            for op in (tc["ops"] as! [[String: Any]]) {
                applyFixtureOp(model, controller, op)
                if model.isInTxn {
                    model.commitTxn()
                }
            }
        } else {
            model.beginTxn()
            for op in (tc["ops"] as! [[String: Any]]) {
                applyFixtureOp(model, controller, op)
            }
            model.commitTxn()
        }

        let actual = documentToTestJson(model.document)
        #expect(actual == expected, "Operation test '\(name)' failed")

        if let wantUndo = tc["expected_can_undo"] as? Bool {
            #expect(model.canUndo == wantUndo,
                    "Operation test '\(name)': canUndo is \(model.canUndo), expected \(wantUndo)")
        }

        if let wantSummary = tc["expected_fill_summary"] as? String {
            let got: String
            switch selectionFillSummary(model.document) {
            case .noSelection: got = "no_selection"
            case .mixed: got = "mixed"
            case .uniform(nil): got = "uniform:none"
            case .uniform(let f?):
                if abs(f.opacity - 1.0) < 1e-6 {
                    got = "uniform:#\(f.color.toHex())"
                } else {
                    got = String(format: "uniform:#%@@%.2f", f.color.toHex(), f.opacity)
                }
            }
            #expect(got == wantSummary,
                    "Operation test '\(name)': fill summary is '\(got)', expected '\(wantSummary)'")
        }

        // checkpoint_equivalence gate (OP_LOG.md §6): the journal must replay to
        // the same document as the snapshot path. Runs on EVERY operations
        // fixture.
        let replayed = replayJournal(svg, model.journal, model.journalHeadValue)
        #expect(replayed == actual,
            "checkpoint_equivalence gate failed for '\(name)': journal replay != snapshot path")
    }
}

/// The canonical recorded-live-element document (RECORDED_ELEMENTS.md): a
/// recorded element whose recipe copies its input "eye" and translates the copy
/// +50x. Built identically in every app's harness, so its documentToTestJson
/// serialization (the recipe + inputs) is the cross-language pin. Mirrors Rust
/// `recorded_canonical_document`.
private func recordedCanonicalDocument() -> Document {
    let recipe = [
        PrimitiveOp(op: "copy", params: ["from": ["eye"], "dx": 0.0, "dy": 0.0], targets: []),
        PrimitiveOp(op: "translate", params: ["ids": ["$0"], "dx": 50.0, "dy": 0.0], targets: []),
    ]
    let rec = RecordedElem(ops: recipe, inputs: [ElementRef("eye")], name: nil, id: "rec")
    let layer = Layer(children: [.live(.recorded(rec))])
    return Document(layers: [layer], selectedLayer: 0, selection: [], artboards: [])
}

/// The canonical TRANSFORMED document (council 2026-10-16, ruling 4): an OFF
/// 200 % x 300 % wrapper of a named, stroked, rotated rect, inside an ON shear
/// wrapper with its own id, name, opacity and transform. Mirrors Rust
/// `transformed_canonical_document`.
private func transformedCanonicalDocument() -> Document {
    let rect: Element = .rect(Rect(x: 1, y: 2, width: 10, height: 5,
                                   fill: Fill(color: Color(r: 1, g: 0, b: 0)),
                                   stroke: Stroke(color: Color(r: 0, g: 0, b: 0), width: 1),
                                   transform: .rotate(30), name: "box", id: "r"))
    let off = TransformedElem(child: rect, matrix: .scale(2, 3), scaleStrokes: false)
    let on = TransformedElem(child: .live(.transformed(off)), matrix: .shear(0.25, 0), scaleStrokes: true,
                             name: "scaled", id: "w", transform: .translate(5, 7), opacity: 0.5)
    let layer = Layer(children: [.live(.transformed(on))])
    return Document(layers: [layer], selectedLayer: 0, selection: [], artboards: [])
}

/// Cross-language pin: a nested Transformed wrapper serializes byte-identically
/// in both active ports, through test JSON. Mirrors Rust
/// `transformed_cross_language`.
@Test func transformedCrossLanguage() {
    let actual = documentToTestJson(transformedCanonicalDocument())
    let expected = readFixture("operations/transformed_nested.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    if actual != expected {
        print("=== EXPECTED (transformed_nested) ===")
        print(expected)
        print("=== ACTUAL (transformed_nested) ===")
        print(actual)
    }
    #expect(actual == expected, "transformed cross-language serialization mismatch")
}

/// Cross-language pin (RECORDED_ELEMENTS.md §8): a recorded element's recipe +
/// inputs serialize byte-identically across the four native apps. Mirrors Rust
/// `recorded_cross_language`.
@Test func recordedCrossLanguage() {
    let actual = documentToTestJson(recordedCanonicalDocument())
    let expected = readFixture("operations/recorded_eye.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    if actual != expected {
        print("=== EXPECTED (recorded_eye) ===")
        print(expected)
        print("=== ACTUAL (recorded_eye) ===")
        print(actual)
    }
    #expect(actual == expected, "recorded cross-language serialization mismatch")
}

@Test func operationSelectAndMove() throws {
    try runOperationFixture("select_and_move.json")
}

/// S-3, THE MOVE LAW, cross-language: a `move_selection` delta is DOCUMENT
/// space, so a TRANSFORMED element must end up displaced by exactly that delta
/// on the page — which means its LOCAL coordinates must change by something
/// else. Twin: Rust `operation_move_transform_aware`.
///
/// ⚠️ WHAT THIS GATES, STATED NARROWLY: the two ports agreeing BYTE FOR BYTE.
/// Both goldens were derived from a Rust run, so this is a symmetry gate, not
/// an independent oracle for the law — which is what the family is for
/// (`required_consumers: [rust, swift]`, `port_symmetry: true`). The LAW is
/// gated by `MoveSelectionTransformTests`, which measures the document-space
/// bbox origin against the delta in this port's own terms.
///
/// ANTI-VACUITY, readable from the goldens themselves: the transform-blind
/// answer is the delta applied raw, i.e. x=12, y=-7. `move_translated_rect`
/// carries exactly that (correctly — a translation has an identity linear
/// part), while `move_rotated_rect` carries x=3.535568, y=-13.435158. A port
/// that skipped the conversion would produce 12 / -7 for BOTH and fail the
/// second, so the pair is a contrast, not two copies of one case.
@Test func operationMoveTransformAware() throws {
    try runOperationFixture("move_transform_aware.json")
}

@Test func operationUndoRedoLaws() throws {
    try runOperationFixture("undo_redo_laws.json")
}

@Test func operationControllerOps() throws {
    try runOperationFixture("controller_ops.json")
}

/// Row 169: the opacity-mask ops; the same file as Rust's `mask_ops_fixture`.
@Test func maskOpsFixture() throws {
    try runOperationFixture("mask_ops.json")
}

/// Tspan character-attribute writes (TSPAN.md "Character attribute writes"):
/// `set_character_attribute` over a mid-word range, the whole range, and a
/// merge-inducing write, each byte-matching the Rust-authored golden and
/// replaying through the checkpoint_equivalence gate. Rust registered
/// tspan_ops.json long before this port grew the arm — exactly the gap the
/// S4 corpus gate's port-symmetry rule exists to catch.
@Test func operationTspanOps() throws {
    try runOperationFixture("tspan_ops.json")
}

/// Row 786: each selected element exchanges its own two paints.
@Test func operationSwapPaint() throws {
    try runOperationFixture("swap_paint.json")
}

/// Row 802: each selected stroke exchanges its own two ends.
@Test func operationSwapArrowheads() throws {
    try runOperationFixture("swap_arrowheads.json")
}

/// Row 623: per-range fill writes, whole-text fill choice clearing tspan
/// overrides, and per-range colour / fill-opacity edits.
@Test func operationTspanFillOps() throws {
    try runOperationFixture("tspan_fill_ops.json")
}

/// Symbols P2 operation fixtures (SYMBOLS.md §7): make_symbol, place_instance,
/// detach, redefine. Each setup parses through the P1 SVG <defs> codec, runs
/// the op, and pins the canonical JSON all apps must reproduce.
@Test func operationSymbolsOps() throws {
    try runOperationFixture("symbols_ops.json")
}

/// Outline Stroke (STROKES.md): what each kind of element becomes.
@Test func operationOutlineStrokeOps() throws {
    try runOperationFixture("outline_stroke_ops.json")
}

/// Boolean grouping (OP_LOG.md §10 item 3): boolean_union + post-op simplify are
/// one transaction; the gate pins the journal replays to the snapshot-path doc.
@Test func operationBooleanOps() throws {
    try runOperationFixture("boolean_ops.json")
}

/// PASTE AND LAYER STRUCTURE (LAYER_STRUCTURE.md R2/R3, ratified 2026-07-28).
/// Twin of Rust `operation_paste_layers`. §5 of the brief records that
/// `op_apply` had no `paste` verb in EITHER port, so no fixture could reach any
/// paste behaviour and both rulings would have landed unwatched.
///
/// This family is what deletes Swift's name-matching from the DEFAULT path:
/// `paste_one_name_match_still_flattens_into_active` pastes a fragment whose
/// first layer is named "Foreground" — a name the setup document HAS — and
/// requires both children in the ACTIVE layer anyway. Swift used to append into
/// the matched layer, so this case was RED before R2 landed.
@Test func operationPasteLayers() throws {
    try runOperationFixture("paste_layers.json")
}

/// SELECT ALL SELECTS TOP-LEVEL OBJECTS (transcripts/LAYER_STRUCTURE.md §16,
/// D2, RULED 2026-07-28: "keep the Rust shape") — and SELECTION ORDER IS PART
/// OF THE DOCUMENT (§10, D6, ruled the same day). Twin of Rust
/// `operation_select_all_top_level`.
///
/// Neither could be watched before this family. `op_apply` had no `select_all`
/// verb in either port, so nothing shared reached Select All — which is how
/// this port's group branch (a selection holding a group AND its own children)
/// survived unadjudicated. And the canonical-JSON selection serializer sorted
/// by path in BOTH ports, so no golden could see the ORDER a selection was
/// built in.
///
/// `marquee_over_everything_still_expands_groups_unlike_select_all` is the
/// case that stops the repair being made by deleting `selectFlat`'s group
/// branch: that branch is right for the marquee, the caller it was written
/// for, and wrong only for Select All.
@Test func operationSelectAllTopLevel() throws {
    try runOperationFixture("select_all_top_level.json")
}

/// PASTE AND A LOCKED TARGET — transcripts/LAYER_STRUCTURE.md §15 (RULED by JYH
/// 2026-07-28): **refuse when the ARTIST chose the target, divert when the
/// FRAGMENT chose it.** Twin of Rust `operation_paste_locked_layers`.
///
/// Plain Paste targets the ACTIVE layer, so a locked one refuses and the
/// document is byte-identical; preserving Paste targets a layer the fragment
/// named, so a locked one diverts to `"Sky" → "Sky 2"`. Hidden is NOT locked and
/// is appended into normally.
///
/// It is the family `paste_layers.json` said it could not be — that file's own
/// `_doc` records "WHAT THIS FAMILY CANNOT REACH: appending into a LOCKED or
/// HIDDEN matching layer … no `setup_svg` can produce a locked layer", which
/// `jas:locked` (§13.1) retired.
///
/// EVERY GOLDEN HERE IS IMPLEMENTATION-INDEPENDENT: a refusal points at its own
/// family's SETUP golden by file identity, and a divert points at a CONTROL case
/// that pastes a fragment layer literally named "Sky 2" — behaviour this ruling
/// does not touch. So the family was RED in both ports before either moved.
@Test func operationPasteLockedLayers() throws {
    try runOperationFixture("paste_locked_layers.json")
}

/// WHAT THE CLIPBOARD HOLDS DECIDES WHAT PASTE DOES — D4/D5, ratified
/// 2026-07-28 (Swift is canon; Rust drops its internal-clipboard fallback).
/// Twin of Rust `operation_paste_clipboard_text`.
///
/// `paste_layers.json` carries the fragment MARKUP in `svg`, which presupposes
/// the SVG branch was already chosen. This family carries the RAW CLIPBOARD
/// PAYLOAD in `text` — before any branch is chosen — so it is the only thing
/// that can watch the DISPATCH: text becomes a Text element, an empty or
/// unreadable clipboard is a no-op, and an SVG payload still reaches the shared
/// paste body. `paste_clipboard_svg_payload_through_text_equals_the_svg_param`
/// points at `paste_layers.json`'s OWN golden file, so the `text` param cannot
/// be a second copy of the paste body.
@Test func operationPasteClipboardText() throws {
    try runOperationFixture("paste_clipboard_text.json")
}

/// A LIVE COPY IS PASTED WITH ITS ORIGINAL, AND NO PASTE GIVES TWO THINGS ONE
/// ID (SYMBOLS.md §7, Copy and paste). Every golden is a hand-written document,
/// none taken from a port.
@Test func operationPasteLiveCopies() throws {
    try runOperationFixture("paste_live_copies.json")
}

/// REPEATED PASTES STACK WITH CUMULATIVE OFFSETS — `workspace/actions.yaml`
/// paste, a sentence the spec has carried since it was written and which
/// NEITHER active port implemented: the second paste landed exactly on the
/// first. Both ports were wrong together, so the written requirement governs
/// (JYH, 2026-07-28: "follow the spec"). Twin of Rust `operation_paste_stacking`.
///
/// The family pins the three run positions (36 / 60 / 84 in document space) and
/// the four decisions the sentence leaves open — reset keyed to the PAYLOAD,
/// `paste_in_place` outside the run, preserving-layers sharing the one run, and
/// a paste that lands nothing not advancing it.
///
/// `paste_clipboard_text_payload_stacks_too` is the one that matters most:
/// `text` is the raw clipboard payload, which is what production reads in both
/// ports, so a run implemented on the corpus-only `svg` param alone would still
/// leave the artist pasting on one spot.
///
/// UNDO is NOT reachable from here (the runner applies `history` after every
/// transaction) and is pinned by ``PasteStackingTests`` and its Rust twin.
@Test func operationPasteStacking() throws {
    try runOperationFixture("paste_stacking.json")
}

/// LOCK IS INHERITED, NOT MATERIALIZED — transcripts/LAYER_STRUCTURE.md §13
/// (RULED by JYH 2026-07-28). Twin of Rust `operation_lock_inheritance`.
///
/// Drives the two selection seams the ruling names: `select_element` (the
/// path-addressed click, where the element's OWN `isLocked` was read one line
/// above an INHERITED `effectiveVisibility`) and `select_rect` (the marquee).
/// Both op verbs route through the production `Controller` mutators.
///
/// This family could not have existed before `jas:locked` landed the same day
/// (§13.1): every case is seeded from a `setup_svg`, and until then the SVG
/// codec dropped `common.locked` in both ports, so NO shared fixture anywhere
/// could start from a locked document.
@Test func operationLockInheritance() throws {
    try runOperationFixture("lock_inheritance.json")
}

/// G11 step 4: `select_rect` with `root` walks the isolation root's children;
/// without `root` it is the layer walk. Twin of Rust `operation_isolation_marquee`.
@Test func operationIsolationMarquee() throws {
    try runOperationFixture("isolation_marquee.json")
}

/// MATERIALIZATION IS REPEALED — transcripts/LAYER_STRUCTURE.md §13. Twin of
/// Rust `operation_lock_toggle_no_materialization`.
///
/// The shipped spec (`workspace/panels/layers.yaml`, `workspace/actions.yaml`
/// §toggle_element_lock) said locking a container WRITES `locked = true` onto
/// each direct child and restores saved states on unlock. Nothing could see it
/// because the lock button's document work lived only behind a SwiftUI closure
/// — no op verb, no action, no gesture reached it. The `toggle_element_lock`
/// verb this family added routes through the SAME pure
/// `Document.togglingElementLock` the panel calls.
@Test func operationLockToggleNoMaterialization() throws {
    try runOperationFixture("lock_toggle_no_materialization.json")
}

/// §16.4: a selection never holds an element and its own descendant, whoever
/// wrote it, and a duplicate of it is one copy; and a layer in a layer answers
/// as a group does. Rust `operation_outermost_selection`.
@Test func operationOutermostSelection() throws {
    try runOperationFixture("outermost_selection.json")
    try runOperationFixture("layer_in_a_layer.json")
}

/// The Layers panel's drop, one operation (row 310). Rust
/// `operation_move_elements`.
@Test func operationMoveElements() throws {
    try runOperationFixture("move_elements.json")
}

/// Row 810: marquee selection over TransformedElem elements. Rust
/// `operation_marquee_transformed`.
@Test func operationMarqueeTransformed() throws {
    try runOperationFixture("marquee_transformed.json")
}

/// Row 856: marquee selection skips hidden/locked shapes and group members inside
/// `TransformedElem`. Rust `operation_marquee_transformed_hidden_locked`.
@Test func operationMarqueeTransformedHiddenLocked() throws {
    try runOperationFixture("marquee_transformed_hidden_locked.json")
}

/// STATUS-jas item 38 step 2: the Layers row's eye and rename ops, through
/// `Document.cyclingElementVisibility` / `namingElement`. Rust
/// `operation_layers_row_ops`.
@Test func operationLayersRowOps() throws {
    try runOperationFixture("layers_row_ops.json")
    try runOperationFixture("select_path.json")
    try runOperationFixture("set_target_layer.json")
}

/// `Object > Lock` STOPPED MATERIALIZING — transcripts/LAYER_STRUCTURE.md §13.
/// Twin of Rust `operation_lock_selection_no_materialization`.
///
/// The sibling of the family above, and the half of the repeal that was left
/// behind: §13 repaired the Layers-panel path (`Document.togglingElementLock`)
/// and `lockSelection` kept a SECOND, recursive implementation whose
/// `case .group` arm stamped `locked = true` onto every descendant.
///
/// Worse than a leftover once §13.1 landed `jas:locked`: the stamped flags
/// survive save and reload, and under inheritance nothing in the UI can clear
/// one of them — the artist opens the parent and the children stay locked.
///
/// Two of the goldens are the PANEL family's own, by file identity, so the gate
/// states the two paths are one behaviour rather than describing the answer
/// twice.
@Test func operationLockSelectionNoMaterialization() throws {
    try runOperationFixture("lock_selection_no_materialization.json")
}

/// `state.boolean_remove_redundant_points` defaults to FALSE
/// (`workspace/state.yaml`), so the collinear-collapse pass does NOT run on a
/// default boolean. Two rects overlapping in x with the same y-extent: the
/// union's top and bottom edges each carry two vertices the sweep inserted at
/// the operands' vertical edges, and the collapse pass would delete all four.
/// The golden pins them PRESENT, so this fixture discriminates the default
/// rather than being blind to it. It also pins BOOLEAN.md's UNION paint rule:
/// the result carries the frontmost operand's fill and opacity (blue, 0.5).
@Test func operationBooleanCollapseDefault() throws {
    try runOperationFixture("boolean_collapse_default.json")
}

// MARK: - PRESERVATION corpus — the DOCUMENT-LEVEL INVARIANT GATE
//
// transcripts/EDIT_SEMANTICS_FREEZE.md §4.1, the primary enforcement tier, and
// the exact twin of Rust's `preservation_invariants`. The freeze's finding is
// that a per-copy-API battery is structurally blind to the gravest violation
// class — inline container rebuilds are not copy APIs, so no battery would
// ever be written for them. This gate inspects no copy site: it serializes the
// WHOLE document before and after an edit and asserts six invariants over the
// canonical test JSON, "one predicate both ports can fail identically" (§4.2).
//
// A vector may PIN a known violation for this port. A pinned invariant is
// asserted to FAIL, so fixing the site turns this gate red until the pin is
// removed and a pin can never rot into a silent suppression.
// scripts/check_preservation_corpus.py gates the data shape (V1–V5).

/// Every id-bearing element of a canonical document JSON: the ids in document
/// order, and each id's own attributes as key -> canonical-JSON-of-value with
/// `children` stripped (a container that legitimately gained or lost a child
/// still has ITS OWN fields compared — the T4 bystander predicate).
private struct PreservationSnapshot {
    var ids: [String] = []
    var attrs: [String: [String: String]] = [:]
}

private func preservationCanonical(_ value: Any) -> String {
    let data = try! JSONSerialization.data(
        withJSONObject: value, options: [.sortedKeys, .fragmentsAllowed])
    return String(data: data, encoding: .utf8)!
}

private func preservationWalk(_ node: Any, _ snap: inout PreservationSnapshot) {
    if let arr = node as? [Any] {
        for item in arr { preservationWalk(item, &snap) }
        return
    }
    guard let obj = node as? [String: Any] else { return }
    if obj["type"] != nil, let id = obj["id"] as? String {
        snap.ids.append(id)
        var fields: [String: String] = [:]
        for (k, v) in obj where k != "children" {
            fields[k] = preservationCanonical(v)
        }
        snap.attrs[id] = fields
    }
    for key in ["layers", "children", "symbols"] {
        if let v = obj[key] { preservationWalk(v, &snap) }
    }
}

private func preservationSnapshot(_ docJson: String) -> PreservationSnapshot {
    let parsed = try! JSONSerialization.jsonObject(
        with: docJson.data(using: .utf8)!, options: [])
    var snap = PreservationSnapshot()
    preservationWalk(parsed, &snap)
    return snap
}

/// Evaluate the six document-level invariants for one vector. `nil` = held.
private func preservationInvariantsFor(
    _ tc: [String: Any], _ before: PreservationSnapshot, _ after: PreservationSnapshot
) -> [(String, String?)] {
    let subject = Set(tc["subject_ids"] as! [String])
    let consumed = Set(tc["consumed_ids"] as! [String])
    let speaksTo = Set(tc["speaks_to"] as! [String])
    let wantFresh = corpusInt(tc["expected_fresh_ids"])!

    let beforeSet = Set(before.ids)
    let afterSet = Set(after.ids)
    var out: [(String, String?)] = []

    // id_uniqueness — the REFERENCE_GRAPH.md §2.5 uniqueness invariant.
    var counts: [String: Int] = [:]
    for id in after.ids { counts[id, default: 0] += 1 }
    let dups = counts.filter { $0.value > 1 }.keys.sorted()
    out.append(("id_uniqueness", dups.isEmpty ? nil
        : "id(s) appear more than once after the edit: \(dups)"))

    // id_survival — every identity the edit did not consume is still there.
    let lost = beforeSet.filter { !consumed.contains($0) && !afterSet.contains($0) }.sorted()
    out.append(("id_survival", lost.isEmpty ? nil
        : "id(s) present before and NOT consumed vanished: \(lost)"))

    // consumed_ids_die — over-preservation is a violation too (§3.3).
    let survived = consumed.filter { afterSet.contains($0) }.sorted()
    out.append(("consumed_ids_die", survived.isEmpty ? nil
        : "id(s) the edit consumed rode out on the result: \(survived)"))

    // fresh_ids — how many identities the edit minted.
    let fresh = afterSet.subtracting(beforeSet).sorted()
    out.append(("fresh_ids", fresh.count == wantFresh ? nil
        : "expected \(wantFresh) freshly minted id(s), got \(fresh.count) (\(fresh))"))

    // bystanders_unchanged — T4, including the containers the edit rebuilt to
    // reach its target. Compared only for bystanders that still carry their id;
    // a bystander whose id was destroyed is id_survival's failure, not this one's.
    var bystFail: [String] = []
    for id in beforeSet.sorted() {
        if subject.contains(id) || consumed.contains(id) { continue }
        guard let b = before.attrs[id], let a = after.attrs[id] else { continue }
        // Report the DIFFERING KEYS only — dumping both whole attribute maps
        // buries the one changed field under twenty unchanged ones.
        for key in Set(b.keys).union(a.keys).sorted() where b[key] != a[key] {
            bystFail.append("\(id).\(key): \(b[key] ?? "<absent>") -> \(a[key] ?? "<absent>")")
        }
    }
    out.append(("bystanders_unchanged", bystFail.isEmpty ? nil
        : "bystander attributes changed: \(bystFail)"))

    // subject_fields_only — clause 1: only the spoken-to keys may differ.
    var subjFail: [String] = []
    for id in subject.sorted() {
        guard let b = before.attrs[id], let a = after.attrs[id] else { continue }
        for key in Set(b.keys).union(a.keys).sorted() {
            if speaksTo.contains(key) { continue }
            if b[key] != a[key] {
                subjFail.append("\(id).\(key): \(b[key] ?? "<absent>") -> \(a[key] ?? "<absent>")")
            }
        }
    }
    out.append(("subject_fields_only", subjFail.isEmpty ? nil
        : "subject changed keys outside speaks_to \(speaksTo.sorted()): \(subjFail)"))

    return out
}

/// Apply one preservation vector's edit and return the canonical document JSON
/// before and after.
///
/// A vector drives its edit through ONE of two production paths, chosen by its
/// own shape: `events` replays pointer input through the real tool (the gesture
/// corpus's runner), `txns`/`ops` dispatches through `opApply` (the same shape
/// `runOperationFixture` uses). The gesture arm is not a convenience — the blob
/// brush's commit arms are a YAML effect with NO `opApply` verb, so an op-only
/// gate is structurally blind to them, the same shape of blindness §4.1 records
/// for per-copy-API batteries. Mirrors Rust `preservation_invariants`.
/// The setup document a vector names, through whichever of the two doors it
/// declares.
///
/// `setup_svg` is the corpus-wide default. `setup_test_json` exists because the
/// SVG codec has NO counterpart for a mask, a blend mode or a stroke alignment
/// and no port writes a jas: extension for the gradients, the stroke brush or
/// the width profile (the `svg` column of
/// test_fixtures/expected/codec_field_survival.json) — so a corpus whose only
/// door is SVG can never place those on a BYSTANDER, which is exactly the class
/// EDIT_SEMANTICS_FREEZE.md T4 exists to watch. The canonical test JSON carries
/// all twelve, so it is the door that can express the setup the law needs.
/// Mirrors Rust `setup_document`.
private func preservationSetupDocument(_ tc: [String: Any]) -> Document {
    if let name = tc["setup_test_json"] as? String {
        return testJsonToDocument(readFixture("expected/\(name)"))
    }
    return svgToDocument(readFixture("svg/\(tc["setup_svg"] as! String)"))
}

private func runPreservationVector(_ tc: [String: Any]) -> (before: String, after: String) {
    let beforeJson = documentToTestJson(preservationSetupDocument(tc))

    if tc["events"] != nil {
        return (beforeJson, documentToTestJson(runGestureModel(tc).document))
    }

    let model = Model(document: preservationSetupDocument(tc))
    let controller = Controller(model: model)
    if let txns = tc["txns"] as? [[String: Any]] {
        for txn in txns {
            model.beginTxn()
            if let txnName = txn["name"] as? String { model.nameTxn(txnName) }
            for op in (txn["ops"] as! [[String: Any]]) {
                applyFixtureOp(model, controller, op)
            }
            model.commitTxn()
        }
    } else {
        model.beginTxn()
        for op in (tc["ops"] as! [[String: Any]]) {
            applyFixtureOp(model, controller, op)
        }
        model.commitTxn()
    }
    return (beforeJson, documentToTestJson(model.document))
}

/// Read the corpus file and return its vectors, refusing any shape that would
/// let an EMPTIED corpus pass.
///
/// Measured on 2026-07-28: with the file rewritten to `[]` this test passed in
/// 0.001s, and so did its Rust twin and both script gates — the loop below has
/// nothing to iterate and every assertion inside it is skipped rather than
/// failed. The floor is declared by the corpus itself (`min_vectors`) so it
/// lives in ONE place instead of as a magic number in four, and the bare-array
/// form is REFUSED rather than tolerated, because a tolerant reader would
/// accept `[]` again. Mirrors Rust `preservation_vectors`.
private func preservationVectors(_ raw: String) throws -> [[String: Any]] {
    let root = try JSONSerialization.jsonObject(
        with: raw.data(using: .utf8)!, options: [])
    guard let obj = root as? [String: Any] else {
        Issue.record("""
            the preservation corpus's top level must be an OBJECT carrying \
            'min_vectors' and 'vectors' — a bare array cannot declare its own \
            floor, which is how emptying it to `[]` turned all four gates green
            """)
        return []
    }
    guard let min = corpusInt(obj["min_vectors"]), min >= 1 else {
        Issue.record("the preservation corpus must declare an integer 'min_vectors' >= 1 — a floor of zero is not a floor")
        return []
    }
    guard let vectors = obj["vectors"] as? [[String: Any]] else {
        Issue.record("the preservation corpus must carry a 'vectors' array")
        return []
    }
    guard vectors.count >= min else {
        Issue.record("preservation corpus declares min_vectors=\(min) but carries \(vectors.count) — vectors were removed without lowering the floor the corpus states about itself")
        return []
    }
    return vectors
}

/// THE DOCUMENT-LEVEL INVARIANT GATE. Mirrors Rust `preservation_invariants`.
@Test func preservationInvariants() throws {
    let raw = readFixture("preservation/preservation_invariants.json")
    let vectors = try preservationVectors(raw)
    var failures: [String] = []

    for tc in vectors {
        let name = tc["name"] as! String
        let (beforeJson, afterJson) = runPreservationVector(tc)
        let before = preservationSnapshot(beforeJson)
        let after = preservationSnapshot(afterJson)

        // Runtime anti-vacuity (the data-shape half lives in
        // scripts/check_preservation_corpus.py).
        #expect(beforeJson != afterJson,
            "preservation vector '\(name)' left the document byte-identical — every invariant over it would be vacuously true")
        let named = (tc["subject_ids"] as! [String]) + (tc["consumed_ids"] as! [String])
        for id in named {
            #expect(before.ids.contains(id),
                "preservation vector '\(name)' names id '\(id)', which is absent from the loaded setup document")
        }
        #expect(before.ids.contains(where: { !named.contains($0) }),
            "preservation vector '\(name)' has no bystander — T4 is unwatchable here")

        // `bystander_fields_present` (optional) is the DOCUMENT-LEVEL form of
        // §3.1's anti-vacuity guard: "every battery asserts its fixture differs
        // from the default in every non-subject field, because a rich fixture
        // that silently decays to defaults passes on nothing".
        // `bystanders_unchanged` compares before against after, so a setup that
        // lost its mask on the way IN would compare two identical mask-less
        // snapshots and pass. Naming a field here asserts the BEFORE snapshot
        // really carries it.
        //
        // A dotted name `a.b` means: top-level key `a` is present and its
        // canonical JSON value contains the key `b` — the shape that reaches
        // the four stroke fields, which live inside the `stroke` value rather
        // than beside it. Mirrors Rust's arm in
        // `assert_preservation_not_vacuous`.
        if let present = tc["bystander_fields_present"] as? [String: [String]] {
            for (id, keys) in present.sorted(by: { $0.key < $1.key }) {
                #expect(!named.contains(id),
                    "preservation vector '\(name)' lists '\(id)' under bystander_fields_present, but the vector NAMES it — a subject is not a bystander")
                guard let attrs = before.attrs[id] else {
                    Issue.record("preservation vector '\(name)' names bystander '\(id)', which is absent from the loaded setup document")
                    continue
                }
                for key in keys {
                    if let dot = key.firstIndex(of: ".") {
                        let outer = String(key[key.startIndex..<dot])
                        let inner = String(key[key.index(after: dot)...])
                        guard let v = attrs[outer] else {
                            Issue.record("preservation vector '\(name)': bystander '\(id)' has no '\(outer)' at all, so '\(key)' cannot be carried")
                            continue
                        }
                        #expect(v.contains("\"\(inner)\":"),
                            "preservation vector '\(name)': bystander '\(id)' was declared to carry '\(key)', but its '\(outer)' is \(v) — the fixture decayed to defaults")
                    } else {
                        #expect(attrs[key] != nil,
                            "preservation vector '\(name)': bystander '\(id)' was declared to carry '\(key)', but the loaded setup does not — the fixture decayed to defaults and every invariant over that field is vacuous")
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
        // tolerate it. Mirrors Rust's arm in
        // `assert_preservation_not_vacuous`.
        if let mustChange = tc["must_change"] as? [String] {
            for id in (tc["subject_ids"] as! [String]) {
                guard let b = before.attrs[id], let a = after.attrs[id] else {
                    Issue.record("preservation vector '\(name)' declares must_change but subject '\(id)' is missing from one of the snapshots")
                    continue
                }
                for key in mustChange {
                    #expect(b[key] != a[key],
                        "preservation vector '\(name)' claims the edit rewrites \(id).\(key), but it is unchanged — the claim is stale, or the behaviour it watches has regressed")
                }
            }
        }

        let rows = (tc["expected_violations"] as! [String: Any])["swift"] as! [[String: Any]]
        let pinned = rows.map { ($0["invariant"] as! String, $0["row"] as! String) }
        failures += preservationPinReport(
            name, pinned, preservationInvariantsFor(tc, before, after))
    }

    #expect(failures.isEmpty,
        "preservation invariant gate: \(failures.count) failure(s):\n  \(failures.joined(separator: "\n  "))")
}

/// Fold one vector's evaluated invariants against its PINS.
///
/// Extracted so `preservationPinInversion` can drive it directly. The inversion
/// arm below — a pinned violation that now HOLDS is a FAILURE — is the
/// mechanism that stops a pin from rotting into a silent suppression, and it is
/// exercised ZERO times by the shipped corpus, where every vector declares
/// `expected_violations: []`. A mechanism no data exercises is one refactor
/// away from being deleted by accident. Mirrors Rust `preservation_pin_report`.
private func preservationPinReport(
    _ name: String, _ pinned: [(String, String)], _ results: [(String, String?)]
) -> [String] {
    var failures: [String] = []
    for (inv, result) in results {
        let pin = pinned.first { $0.0 == inv }
        if pin == nil, let why = result {
            failures.append("[\(name)] \(inv) VIOLATED: \(why)")
        } else if let pin, result == nil {
            failures.append(
                "[\(name)] \(inv) is PINNED as a known violation (\(pin.1)) but now HOLDS — remove the pin from the vector")
        }
    }
    return failures
}

/// THE PIN INVERSION, as a truth table. Twin of Rust
/// `preservation_pin_inversion`; the two assert the same four cells with the
/// same strings, so the ports cannot drift on what a pin MEANS.
@Test func preservationPinInversion() {
    let pin = [("bystanders_unchanged", "some/site.swift:1 — the row this pin cites")]
    let violated: [(String, String?)] =
        [("bystanders_unchanged", "grp.mask: {...} -> <absent>")]
    let holds: [(String, String?)] = [("bystanders_unchanged", nil)]

    // 1. UNPINNED + violated → reported as a violation.
    var out = preservationPinReport("v", [], violated)
    #expect(out.count == 1, "unpinned violation must be reported: \(out)")
    #expect(out.first?.contains("bystanders_unchanged VIOLATED") == true, "\(out)")

    // 2. PINNED + violated → silent; the pin is doing its job.
    #expect(preservationPinReport("v", pin, violated).isEmpty,
            "a pinned violation that still reproduces must be silent")

    // 3. PINNED + holds → THE INVERSION. Repairing the site reds the gate until
    //    the pin is deleted.
    out = preservationPinReport("v", pin, holds)
    #expect(out.count == 1, "a repaired pinned site must red the gate: \(out)")
    #expect(out.first?.contains("is PINNED as a known violation") == true
            && out.first?.contains("but now HOLDS") == true
            && out.first?.contains("some/site.swift:1") == true,
            "the inversion must name the pin's own row: \(out)")

    // 4. UNPINNED + holds → silent, the ordinary green case.
    #expect(preservationPinReport("v", [], holds).isEmpty)

    // 5. A pin on a DIFFERENT invariant does not suppress this one — the match
    //    is per-invariant, not per-vector.
    out = preservationPinReport("v", [("id_survival", "elsewhere")],
                                [("bystanders_unchanged", "boom")])
    #expect(out.count == 1, "a pin must not suppress a sibling invariant: \(out)")
}

// MARK: - OP_LOG.md §9 verb33 unification fixtures (P1–P7)
//
// The shared test_fixtures/operations/* fixtures the Rust P1–P7 phases added are
// the ORACLE: each replays through the Swift `opApply` and byte-matches its
// golden (documentToTestJson), exactly as the pre-existing operations fixtures
// do, plus the checkpoint_equivalence replay gate. The claim that this file's
// operations registrations match Rust's is no longer aspirational comment-ware:
// scripts/check_corpus_manifest.py (the S4 corpus gate, run in CI) enforces
// Rust/Swift registration symmetry for the operations family — it is what
// caught tspan_ops.json registered in Rust only.

// P1 — print-config setters (8 verbs). The single source fixture
// print_config_setters.json carries 5 sub-cases (document_setup,
// preferences_root, output_and_inks, graphics_cm_marks_advanced,
// type_mismatch_skips); the per-case print_config_*.json files are their
// expected-document goldens, not separate source fixtures.
@Test func operationPrintConfigSetters() throws { try runOperationFixture("print_config_setters.json") }

// P2 — artboard reorder / field setters (5 verbs).
@Test func operationArtboardSetFieldBatch() throws { try runOperationFixture("artboard_set_field_batch.json") }
@Test func operationArtboardReorder() throws { try runOperationFixture("artboard_reorder.json") }
@Test func operationArtboardRearrange() throws { try runOperationFixture("artboard_rearrange.json") }
@Test func operationArtboardDelete() throws { try runOperationFixture("artboard_delete.json") }

// P3 — artboard create / duplicate (value-in-op ids).
@Test func operationArtboardCreate() throws { try runOperationFixture("artboard_create.json") }
@Test func operationArtboardDuplicate() throws { try runOperationFixture("artboard_duplicate.json") }

// P4 — structural delete / insert (value-in-op element JSON).
@Test func operationStructuralDeleteAt() throws { try runOperationFixture("structural_delete_at.json") }
@Test func operationStructuralDeleteSelection() throws { try runOperationFixture("structural_delete_selection.json") }
@Test func operationStructuralInsertAfter() throws { try runOperationFixture("structural_insert_after.json") }
@Test func operationStructuralInsertAt() throws { try runOperationFixture("structural_insert_at.json") }

// EDIT_SEMANTICS_FREEZE.md T4 — the BYSTANDER CLAUSE, as a cross-port byte gate:
// *an edit preserves, unchanged, every element it does not name — including the
// containers it rebuilds to reach its target.* Each vector reaches a GRANDCHILD
// (path [0, 0, i]) through a Layer and a Group that both carry an `id` and a
// `name`, and — in the replace vector — through a Group the artist has hidden.
// The golden was generated by the conforming port (Rust) and pins every
// container attribute the shared test-JSON encoding can see. Registered in both
// ports because the ratification condition rules that the law is not enforced
// until the CORPUS can see it: a per-port unit test alone does not discharge it.
@Test func operationBystanderContainers() throws { try runOperationFixture("bystander_containers.json") }
@Test func operationSelectionAfterStructuralEdits() throws { try runOperationFixture("selection_after_structural_edits.json") }

@Test func operationFocusPathsAfterStructuralEdits() throws {
    let raw = readFixture("operations/focus_paths_after_structural_edits.json")
    let data = raw.data(using: .utf8)!
    let root = try JSONSerialization.jsonObject(with: data) as! [String: Any]
    let cases = root["cases"] as! [[String: Any]]

    func findById(_ doc: Document, _ targetId: String) -> Element? {
        func walk(_ el: Element) -> Element? {
            if el.id == targetId { return el }
            switch el {
            case .group(let g):
                for c in g.children { if let h = walk(c) { return h } }
            case .layer(let l):
                for c in l.children { if let h = walk(c) { return h } }
            case .live(.transformed(let t)):
                if let h = walk(t.child) { return h }
            default: break
            }
            return nil
        }
        for layer in doc.layers {
            if let h = walk(.layer(layer)) { return h }
        }
        return nil
    }

    func maskChildIds(_ el: Element?) -> [String] {
        var cur = el
        while case .live(.transformed(let t)) = cur, cur?.mask == nil {
            cur = t.child
        }
        guard let m = cur?.mask else { return [] }
        if case .group(let g) = m.subtreeElement {
            return g.children.compactMap(\.id)
        }
        return []
    }

    func buildMask(_ item: [String: Any], _ id: String) -> Mask? {
        guard (item["masked"] as? Bool) == true else { return nil }
        let mc = Element.rect(Rect(x: 0, y: 0, width: 5, height: 5, id: "m_\(id)"))
        return Mask(
            subtreeElement: .group(Group(children: [mc])),
            clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil
        )
    }

    func buildItem(_ item: [String: Any], _ name: String) -> Element? {
        let id = item["id"] as! String
        let opacity = (item["opacity"] as? NSNumber)?.doubleValue ?? 1.0
        let mode: BlendMode = (item["mode"] as? String) == "multiply" ? .multiply : .normal
        switch item["type"] as! String {
        case "rect":
            let x = (item["x"] as! NSNumber).doubleValue
            return .rect(Rect(x: x, y: 0, width: 10, height: 10, opacity: opacity, blendMode: mode, mask: buildMask(item, id), id: id))
        case "text":
            let x = (item["x"] as! NSNumber).doubleValue
            let y = (item["y"] as! NSNumber).doubleValue
            let content = item["content"] as! String
            return .text(Text(x: x, y: y, content: content, fontSize: 12, id: id))
        case "group":
            let sub = (item["children"] as! [[String: Any]]).compactMap { buildItem($0, name) }
            return .group(Group(children: sub, opacity: opacity, blendMode: mode, mask: buildMask(item, id), id: id))
        case "reference":
            let target = item["target"] as! String
            return .live(.reference(ReferenceElem(
                target: ElementRef(target), name: nil, id: id, opacity: opacity, blendMode: mode, mask: buildMask(item, id)
            )))
        case "transformed":
            guard let childDict = item["child"] as? [String: Any],
                  let child = buildItem(childDict, name) else {
                Issue.record("\(name): missing transformed child")
                return nil
            }
            let scaleStrokes = (item["scale_strokes"] as? Bool) ?? true
            return .live(.transformed(TransformedElem(
                child: child,
                matrix: Transform.scale(2.0, 2.0),
                scaleStrokes: scaleStrokes,
                id: id,
                opacity: opacity,
                blendMode: mode,
                mask: buildMask(item, id)
            )))
        default:
            Issue.record("\(name): unknown item type")
            return nil
        }
    }

    for tc in cases {
        let name = tc["name"] as! String
        let children: [Element] = (tc["items"] as! [[String: Any]]).compactMap { buildItem($0, name) }
        let sel = (tc["initial_selection"] as! [[Int]]).map { ElementSelection.all($0) }
        let doc = Document(layers: [Layer(name: "L1", children: children)], selectedLayer: 0, selection: sel)
        let model = Model(document: doc)
        let ctrl = Controller(model: model)
        let initFocus = tc["initial_focus"] as! [String: Any]

        var hitPathForOpen: ElementPath? = nil
        let ctx = ToolContext(
            model: model,
            controller: ctrl,
            hitTestSelection: { _ in false },
            hitTestHandle: { _ in nil },
            hitTestText: { _ in
                guard let p = hitPathForOpen, case .text(let t)? = model.document.tryGetElement(p) else { return nil }
                return (p, t)
            },
            hitTestPathCurve: { _, _ in nil },
            requestUpdate: {},
            drawElementOverlay: { _, _, _ in }
        )
        let tool = TypeTool()

        if let mp = initFocus["editing_target_mask"] as? [Int] {
            model.editingTarget = EditingTarget.mask(mp)
        }
        if let ip = initFocus["mask_isolation"] as? [Int] {
            model.maskIsolationPath = ip
        }
        if let kp = initFocus["align_key"] as? [Int] {
            let marker: [String: Any] = ["__path__": kp]
            model.stateStore.set("align_key_object_path", marker)
            model.stateStore.setPanel("align_panel_content", "key_object_path", marker)
        }
        if let tp = initFocus["typing_path"] as? [Int] {
            hitPathForOpen = tp
            tool.onPress(ctx, x: 15, y: 25, shift: false, alt: false)
            tool.onRelease(ctx, x: 15, y: 25, shift: false, alt: false)
            hitPathForOpen = nil
            for _ in 0..<10 {
                _ = tool.onKeyEvent(ctx, "ArrowRight", KeyMods())
            }
            #expect(tool.isEditing(), "\(name): failed to open initial typing session")
        }

        for step in tc["steps"] as! [[String: Any]] {
            if step["op"] != nil {
                model.beginTxn()
                let err = opApply(model, ctrl, step)
                #expect(err == nil, "\(name): opApply failed: \(String(describing: err))")
                model.commitTxn()
            } else if (step["undo"] as? Bool) == true {
                model.undo()
            } else if (step["redo"] as? Bool) == true {
                model.redo()
            } else if (step["release_transform"] as? Bool) == true {
                ctrl.releaseTransform()
            } else if let st = step["add_stroke"] as? [String: Any] {
                let sid = st["id"] as! String
                ctrl.addElement(.rect(Rect(x: 1, y: 1, width: 3, height: 3, id: sid)))
            } else if let k = step["type_key"] as? String {
                _ = tool.onKeyEvent(ctx, k, KeyMods())
            }
        }

        let exp = tc["expect"] as! [String: Any]
        if exp.keys.contains("editing_target_mask") {
            let want = exp["editing_target_mask"] as? [Int]
            let got: [Int]?
            if case .mask(let p) = model.editingTarget { got = p } else { got = nil }
            #expect(got == want, "\(name): editing_target_mask got \(String(describing: got)) want \(String(describing: want))")
        }
        if exp.keys.contains("mask_isolation") {
            let want = exp["mask_isolation"] as? [Int]
            #expect(model.maskIsolationPath == want, "\(name): mask_isolation got \(String(describing: model.maskIsolationPath)) want \(String(describing: want))")
        }
        if exp.keys.contains("typing_path") {
            let want = exp["typing_path"] as? [Int]
            let got = model.currentEditSession?.path
            #expect(got == want, "\(name): typing_path got \(String(describing: got)) want \(String(describing: want))")
        }
        if exp.keys.contains("align_key") {
            let want = exp["align_key"] as? [Int]
            let got = alignPathValue(model.stateStore.getPanel("align_panel_content", "key_object_path"))
                ?? alignPathValue(model.stateStore.get("align_key_object_path"))
            #expect(got == want, "\(name): align_key got \(String(describing: got)) want \(String(describing: want))")
        }
        if exp.keys.contains("stroke_in_mask_of_id") {
            if let mid = exp["stroke_in_mask_of_id"] as? String {
                let ids = maskChildIds(findById(model.document, mid))
                #expect(ids.contains("new_stroke"), "\(name): stroke missing from mask of \(mid), got \(ids)")
            }
            if let li = exp["stroke_in_layer_index"] as? Int {
                let lids = model.document.layers[li].children.compactMap { $0.id }
                #expect(lids.contains("new_stroke"), "\(name): stroke missing from layer \(li), got \(lids)")
            }
        }
        if let uid = exp["untouched_mask_of_id"] as? String {
            let ids = maskChildIds(findById(model.document, uid))
            #expect(!ids.contains("new_stroke"), "\(name): stroke wrongly landed in mask of \(uid): \(ids)")
        }
        if let map = exp["text_by_id"] as? [String: String] {
            for (tid, wantTxt) in map {
                let el = findById(model.document, tid)
                if case .text(let t)? = el {
                    #expect(t.content == wantTxt, "\(name): text \(tid) content got \(t.content) want \(wantTxt)")
                } else {
                    Issue.record("\(name): missing text \(tid)")
                }
            }
        }
    }
}

@Test func operationToolEffectsFocusAndSelectionRemap() throws {
    let raw = readFixture("operations/tool_effects_focus_and_selection_remap.json")
    let data = raw.data(using: .utf8)!
    let root = try JSONSerialization.jsonObject(with: data) as! [String: Any]
    let cases = root["cases"] as! [[String: Any]]

    func buildMask(_ item: [String: Any], _ id: String) -> Mask? {
        guard (item["masked"] as? Bool) == true else { return nil }
        let mc = Element.rect(Rect(x: 0, y: 0, width: 5, height: 5, id: "m_\(id)"))
        return Mask(
            // A mask that is no container takes no drawing: a blob then goes
            // into the layer though the mask is edited.
            subtreeElement: (item["mask_is_a_shape"] as? Bool) == true ? mc : .group(Group(children: [mc])),
            clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil
        )
    }

    func buildItem(_ item: [String: Any], _ name: String) -> Element? {
        let id = item["id"] as! String
        let mask = buildMask(item, id)
        switch item["type"] as! String {
        case "rect":
            let x = (item["x"] as! NSNumber).doubleValue
            let y = (item["y"] as? NSNumber)?.doubleValue ?? 0.0
            return .rect(Rect(x: x, y: y, width: 10, height: 10, mask: mask, id: id))
        case "path":
            var cmds: [PathCommand] = []
            for c in item["d"] as! [[String: Any]] {
                switch c["cmd"] as! String {
                case "M":
                    cmds.append(.moveTo((c["x"] as! NSNumber).doubleValue, (c["y"] as! NSNumber).doubleValue))
                case "L":
                    cmds.append(.lineTo((c["x"] as! NSNumber).doubleValue, (c["y"] as! NSNumber).doubleValue))
                case "Z":
                    cmds.append(.closePath)
                default:
                    Issue.record("\(name): unexpected path cmd")
                    return nil
                }
            }
            let fill: Fill? = (item["fill"] as? String).flatMap { Color.fromHex($0) }.map { Fill(color: $0) }
            let stroke: Stroke? = fill != nil ? nil : Stroke(color: Color.fromHex("#000000")!, width: 1.0)
            let toolOrigin = item["tool_origin"] as? String
            return .path(Path(
                d: cmds, fill: fill, stroke: stroke,
                mask: mask, toolOrigin: toolOrigin, id: id, fillRule: .nonzero
            ))
        default:
            Issue.record("\(name): unknown item type")
            return nil
        }
    }

    func checkExpect(_ model: Model, _ exp: [String: Any], _ label: String) {
        if let wantArr = exp["selection"] as? [[Int]] {
            let got = model.document.selection.map(\.path).sorted { $0.lexicographicallyPrecedes($1) }
            let want = wantArr.sorted { $0.lexicographicallyPrecedes($1) }
            #expect(got == want, "\(label): selection got \(got) want \(want)")
        }
        if exp.keys.contains("editing_target_mask") {
            let want = exp["editing_target_mask"] as? [Int]
            let got: [Int]?
            if case .mask(let p) = model.editingTarget { got = p } else { got = nil }
            #expect(got == want, "\(label): editing_target_mask got \(String(describing: got)) want \(String(describing: want))")
        }
        if exp.keys.contains("mask_isolation") {
            let want = exp["mask_isolation"] as? [Int]
            #expect(model.maskIsolationPath == want, "\(label): mask_isolation got \(String(describing: model.maskIsolationPath)) want \(String(describing: want))")
        }
        if let wantId = exp["mask_target_id"] as? String {
            guard case .mask(let mp) = model.editingTarget else {
                Issue.record("\(label): expected open mask target")
                return
            }
            let el = model.document.tryGetElement(mp)
            #expect(el?.id == wantId, "\(label): mask_target_id got \(String(describing: el?.id)) want \(wantId)")
        }
    }

    for tc in cases {
        let name = tc["name"] as! String
        let children: [Element] = (tc["items"] as! [[String: Any]]).compactMap { buildItem($0, name) }
        let sel = (tc["initial_selection"] as! [[Int]]).map { ElementSelection.all($0) }
        let doc = Document(layers: [Layer(name: "L1", children: children)], selectedLayer: 0, selection: sel)
        let model = Model(document: doc)
        let initFocus = tc["initial_focus"] as! [String: Any]
        if let mp = initFocus["editing_target_mask"] as? [Int] {
            model.editingTarget = EditingTarget.mask(mp)
        }
        if let ip = initFocus["mask_isolation"] as? [Int] {
            model.maskIsolationPath = ip
        }

        let store = StateStore()
        store.set("fill_color", "#ff0000")
        store.set("blob_brush_size", 10.0)
        store.set("blob_brush_angle", 0.0)
        store.set("blob_brush_roundness", 100.0)
        if let buf = tc["buffer"] as? [String: Any] {
            let bname = buf["name"] as! String
            pointBuffersClear(bname)
            for pt in buf["points"] as! [[Any]] {
                pointBuffersPush(bname, (pt[0] as! NSNumber).doubleValue, (pt[1] as! NSNumber).doubleValue)
            }
        }

        let effects = buildYamlToolEffects(model: model)
        let effectObj = tc["effect"] as! [String: Any]
        runEffects([effectObj], ctx: [:], store: store, platformEffects: effects)

        checkExpect(model, tc["expect_after"] as! [String: Any], "\(name) [after]")
        model.undo()
        checkExpect(model, tc["expect_after_undo"] as! [String: Any], "\(name) [after undo]")
    }
}

// P5 — group / layer wrapping (multi-step → one op).
@Test func operationWrapInGroup() throws { try runOperationFixture("wrap_in_group.json") }
@Test func operationWrapInLayer() throws { try runOperationFixture("wrap_in_layer.json") }
@Test func operationUnpackGroupAt() throws { try runOperationFixture("unpack_group_at.json") }

// P6 — set_attr_on_selection (brush attrs).
@Test func operationSetAttrOnSelection() throws { try runOperationFixture("set_attr_on_selection.json") }

// The fill/stroke widget's Gradient button (GRADIENT.md §Fill-type coupling).
@Test func operationPromoteToGradient() throws { try runOperationFixture("promote_to_gradient.json") }
// The Color button's demote (GRADIENT.md §Demotion to solid).
@Test func operationDemoteToSolid() throws { try runOperationFixture("demote_to_solid.json") }

// P7 — transforms (scale / rotate / shear / copy).
@Test func operationTransformScale() throws { try runOperationFixture("transform_scale.json") }
/// Route 4 slice 5: `scale_transform` with `wrap: true` wraps, absorbs a same-flag
/// scale over a translation, and nests under a different flag.
@Test func operationTransformScaleWrapped() throws { try runOperationFixture("transform_scale_wrapped.json") }
@Test func operationTransformRotate() throws { try runOperationFixture("transform_rotate.json") }
@Test func operationTransformShear() throws { try runOperationFixture("transform_shear.json") }
@Test func operationTransformCopy() throws { try runOperationFixture("transform_copy.json") }

// MARK: - OP_LOG 3c-1: id-primary op-addressing flip (move / copy / select)

/// OP_LOG.md §5 Fork 4 / 3c-1 — the id-primary op-addressing flip. The fixture
/// carries TWO cases on the SAME `eye.svg` pointing at the SAME golden:
///   - `selrel_move_eye`   : `[select_rect, move_selection]` (selection-relative)
///   - `id_primary_move_eye`: `[select_by_ids, move_by_ids]` (id-primary)
/// Both must produce a BYTE-IDENTICAL document AND selection (the golden is
/// shared), which proves the id-primary verbs replay to the same document+
/// selection as the selection-relative pair — the byte-gate reconciliation. The
/// unchanged `checkpoint_equivalence` gate (run per case by `runOperationFixture`)
/// additionally proves each journals a replay-safe segment. The id-primary verb
/// reads its operand ids from its OWN params, so snapshot and replay apply
/// identical operands (the §7 determinism rule). Mirrors Rust
/// `operation_id_primary_move`.
@Test func operationIdPrimaryMove() throws { try runOperationFixture("id_primary_move.json") }

/// OP_LOG.md §5 Fork 4 / 3c-1 — the id-primary copy verb. Same shared-golden
/// shape as `operationIdPrimaryMove`: `[select_rect, copy_selection]` and
/// `[select_by_ids, copy_by_ids]` produce a byte-identical document (the copy is
/// born id-less on BOTH paths) AND selection. Mirrors Rust
/// `operation_id_primary_copy`.
@Test func operationIdPrimaryCopy() throws { try runOperationFixture("id_primary_copy.json") }

/// 3c-1 determinism check (OP_LOG.md §7): an id-primary op reads its operand ids
/// from its OWN params, NEVER from `doc.selection`, so it applies the SAME
/// operands regardless of the ambient selection. Drive `move_by_ids{["eye"]}`
/// with a DELIBERATELY WRONG ambient selection (the whole layer pre-selected)
/// and confirm the result still equals the shared golden — i.e. the op ignored
/// the ambient selection and moved exactly the operand named in its params.
/// Mirrors Rust `id_primary_move_reads_operand_from_params_not_selection`.
@Test func idPrimaryMoveReadsOperandFromParamsNotSelection() {
    let svg = readFixture("svg/eye.svg")
    let model = Model(document: svgToDocument(svg))
    let controller = Controller(model: model)
    // Poison the ambient selection with an unrelated path — an op that inferred
    // its operand from doc.selection would act on the wrong thing.
    controller.setSelection([ElementSelection.all([0])])
    model.beginTxn()
    opApply(model, controller, ["op": "select_by_ids", "ids": ["eye"]])
    opApply(model, controller, ["op": "move_by_ids", "ids": ["eye"], "dx": 50, "dy": 0])
    model.commitTxn()
    let actual = documentToTestJson(model.document)
    let expected = readFixture("operations/id_primary_move_eye.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    #expect(actual == expected,
        "id-primary move read its operand from params, not the ambient selection")

    // Snapshot==replay even though the snapshot ran with a poisoned ambient
    // selection: the journaled ops carry their own operands, so a fresh replay
    // (no ambient selection) reproduces the document byte-identically.
    let replayed = replayJournal(svg, model.journal, model.journalHeadValue)
    #expect(replayed == actual,
        "id-primary op applies identical operands on snapshot and replay")
}

/// 3c-1 EYE-DEMO RE-DERIVATION PIN (the load-bearing payoff): run a FAITHFUL
/// id-primary journal segment `[select_by_ids, copy_by_ids]` through the SHARED
/// dispatcher (so it is a real, byte-gated, replayable journal segment),
/// normalize the committed segment to a `RecordedElem` via the now-pass-through
/// `captureRecipe`, edit the SOURCE input, re-derive, and confirm the output
/// TRACKS the edited source. The recipe survives source edits with NO selection
/// dependency — the operand ids came from the op params (`from:["eye"]`), never
/// from a select op's resolved selection. Reuses the existing eye-demo golden
/// (`eye_demo_rederived.json`): `copy_by_ids{dx:50}` captures to `copy{dx:50}`,
/// whose re-derivation against the edited source (eye→x=100px) is byte-identical
/// to the selection-relative demo's copy(0)+translate(50) net offset. Mirrors
/// Rust `id_primary_capture_recipe_rederives_on_source_edit`.
@Test func idPrimaryCaptureRecipeRederivesOnSourceEdit() {
    // A faithful id-primary demonstration: select the eye, copy it +50. This is
    // a REAL journal segment opApply replays byte-identically (it is the
    // id_primary_copy fixture's id-primary case).
    let svg = readFixture("svg/eye.svg")
    let model = Model(document: svgToDocument(svg))
    let controller = Controller(model: model)
    model.beginTxn()
    model.nameTxn("id-primary demo")
    opApply(model, controller, ["op": "select_by_ids", "ids": ["eye"]])
    opApply(model, controller, ["op": "copy_by_ids", "from": ["eye"], "dx": 50, "dy": 0])
    model.commitTxn()

    // captureRecipe is a PASS-THROUGH over the id-primary segment: it reads the
    // operand id from the op's `from` PARAM (no selection dependency —
    // select_by_ids' targets are NOT consulted).
    let segment = model.journal.last!.ops
    // Guard: the captured segment is purely id-primary (proves the brittle
    // selection-relative bridge is NOT on this path).
    for op in segment {
        #expect(op.op == "select_by_ids" || op.op == "copy_by_ids",
            "segment is id-primary, got \(op.op)")
    }
    let (recipe, inputs) = captureRecipe(segment)
    #expect(inputs == ["eye"])
    #expect(recipe.count == 1)
    #expect(recipe[0].op == "copy")
    #expect(recordedStrIds(recipe[0].params, "from") == ["eye"])

    // Wrap + re-derive against the EDITED source (eye moved to x=100 px).
    let recorded = RecordedElem(ops: recipe, inputs: inputs.map { ElementRef($0) }, name: nil, id: "rec")
    let editedSvg = svg.replacingOccurrences(of: "x=\"0\" y=\"0\"", with: "x=\"100\" y=\"0\"")
    let editedEl = svgToDocument(editedSvg).getElement([0, 0])
    struct OneResolver: ElementResolver {
        let id: String
        let el: Element
        func resolve(_ ref: ElementRef) -> Element? { ref.id == id ? el : nil }
    }
    let resolver = OneResolver(id: "eye", el: editedEl)
    var visiting: VisitSet = []
    let ps = rings(recorded.evaluateWith(resolver, &visiting))
    let actual = polygonSetToTestJson(ps)
    // The re-derived output tracks the edited source — the SAME golden the
    // selection-relative eye demo pins (the net offset is identical).
    let expected = readFixture("production_capture/eye_demo_rederived.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    #expect(actual == expected,
        "the id-primary recipe re-derived against the edited source, no selection dependency")
}

/// Canonical JSON of the Transaction journal (OP_LOG.md §10 item 4): pins the
/// reserved causal/merge metadata + each op's verb and targets across apps.
/// Fixed key order + deterministic txn-N ids make it byte-shareable. Mirrors
/// journal_to_test_json in the other apps' harnesses.
private func journalToTestJson(_ journal: [Transaction]) -> String {
    func opt(_ s: String?) -> String { s.map { "\"\($0)\"" } ?? "null" }
    let txns = journal.map { (t: Transaction) -> String in
        let ops = t.ops.map { (o: PrimitiveOp) -> String in
            let targets = o.targets.map { "\"\($0)\"" }.joined(separator: ",")
            return "{\"op\":\"\(o.op)\",\"targets\":[\(targets)]}"
        }.joined(separator: ",")
        return "{\"actor\":\"\(t.actor)\",\"label\":\(opt(t.label)),"
            + "\"lamport\":\(t.lamport),\"name\":\(opt(t.name)),"
            + "\"ops\":[\(ops)],\"parent\":\(opt(t.parent)),\"txn_id\":\"\(t.txnId)\"}"
    }.joined(separator: ",")
    return "[\(txns)]"
}

// MARK: - Agent proposals (docs/AGENT_API.md §3), mirrors Rust `proposal_laws`

/// Run one proposal-law step list; returns the model and the ids each refused
/// call named, in order.
private func runProposalSteps(_ setupSvg: String, _ steps: [[String: Any]]) -> (Model, [String]) {
    let model = Model(document: svgToDocument(readFixture("svg/\(setupSvg)")))
    let controller = Controller(model: model)
    var refused: [String] = []
    for step in steps {
        #expect(step.count == 1, "a step has exactly one verb: \(step)")
        let (verb, arg) = step.first!
        var refusal: (String, ProposalRefusal)? = nil
        switch verb {
        case "txn":
            let t = arg as! [String: Any]
            model.beginTxn()
            if let n = t["name"] as? String { model.nameTxn(n) }
            for op in t["ops"] as! [[String: Any]] {
                #expect(opApply(model, controller, op) == nil, "hand op errored: \(op)")
            }
            model.commitTxn()
        case "propose":
            let p = arg as! [String: Any]
            let id = p["id"] as! String
            if let r = model.propose(id: id, actor: p["actor"] as! String,
                                     name: p["name"] as! String,
                                     ops: p["ops"] as! [[String: Any]]) { refusal = (id, r) }
        case "accept":
            let id = arg as! String
            if let r = model.acceptProposal(id) { refusal = (id, r) }
        case "reject":
            let id = arg as! String
            if let r = model.rejectProposal(id) { refusal = (id, r) }
        case "history":
            switch arg as! String {
            case "undo": model.undo()
            case "redo": model.redo()
            default: Issue.record("unknown history directive: \(arg)")
            }
        default:
            Issue.record("unknown proposal-law step verb: \(verb)")
        }
        if let (id, _) = refusal { refused.append(id) }
    }
    return (model, refused)
}

private func journalWithoutActors(_ model: Model) -> String {
    var journal = Array(model.journal[0..<model.journalHeadValue])
    for i in journal.indices { journal[i].actor = "-" }
    return journalToTestJson(journal)
}

private func mcpIsBool(_ v: Any) -> Bool {
    guard let n = v as? NSNumber else { return false }
    return CFGetTypeID(n) == CFBooleanGetTypeID()
}

private func mcpCanonical(_ v: Any) -> String {
    let d = try! JSONSerialization.data(withJSONObject: v, options: [.sortedKeys, .fragmentsAllowed])
    return String(data: d, encoding: .utf8)!
}

/// The `mcp_exchanges.json` matcher (its `_doc` states the rules), the twin of
/// Rust's `mcp_match`. Records an Issue naming the path on any mismatch.
private func mcpMatch(_ want: Any, _ got: Any, _ settled: Any, _ at: String) {
    if let w = want as? String, w == "<any>" { return }
    if let w = want as? String, w == "<settled>" {
        if mcpCanonical(got) != mcpCanonical(settled) { Issue.record("\(at): not the settled document") }
        return
    }
    if let wm = want as? [String: Any] {
        var g: Any = got
        if let t = got as? String, let d = t.data(using: .utf8), let parsed = try? JSONSerialization.jsonObject(with: d) { g = parsed }
        guard let gm = g as? [String: Any] else { Issue.record("\(at): expected an object, got \(got)"); return }
        for (k, wv) in wm {
            guard let gv = gm[k] else { Issue.record("\(at): missing key `\(k)`"); continue }
            mcpMatch(wv, gv, settled, "\(at).\(k)")
        }
        return
    }
    if let wa = want as? [Any] {
        guard let ga = got as? [Any], ga.count == wa.count else { Issue.record("\(at): array length, got \(got)"); return }
        for (i, (wv, gv)) in zip(wa, ga).enumerated() { mcpMatch(wv, gv, settled, "\(at)[\(i)]") }
        return
    }
    if want is NSNull { if !(got is NSNull) { Issue.record("\(at): expected null, got \(got)") }; return }
    if mcpIsBool(want) || mcpIsBool(got) {
        if !(mcpIsBool(want) && mcpIsBool(got) && (want as! Bool) == (got as! Bool)) { Issue.record("\(at): \(want) != \(got)") }
        return
    }
    if let wn = want as? NSNumber, let gn = got as? NSNumber {
        if wn.doubleValue != gn.doubleValue { Issue.record("\(at): \(wn) != \(gn)") }
        return
    }
    if let ws = want as? String, let gs = got as? String {
        if ws != gs { Issue.record("\(at): \"\(ws)\" != \"\(gs)\"") }
        return
    }
    Issue.record("\(at): \(want) != \(got)")
}

/// A3b in Swift, the twin of Rust's `propose_declares_the_op_vocabulary_as_an_enum`:
/// `propose`'s `op` is an enum of the declared vocabulary. The expectation is
/// read from the FILE, not from `McpSession`, and its size is asserted.
@Test func mcpProposeDeclaresTheOpVocabularyAsAnEnum() throws {
    let out = McpSession(model: Model(document: Document(layers: [Layer(children: [])], artboards: [])))
        .handle(#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#)
    let msg = try JSONSerialization.jsonObject(with: Data(out[0].utf8)) as! [String: Any]
    let tools = (msg["result"] as! [String: Any])["tools"] as! [[String: Any]]
    let propose = tools.first { $0["name"] as? String == "propose" }!
    let schema = propose["inputSchema"] as! [String: Any]
    let ops = (schema["properties"] as! [String: Any])["ops"] as! [String: Any]
    let op = ((ops["items"] as! [String: Any])["properties"] as! [String: Any])["op"] as! [String: Any]
    let got = op["enum"] as? [String] ?? []
    let file = try JSONSerialization.jsonObject(with: readFixture("operations/op_vocabulary.json").data(using: .utf8)!) as! [String: Any]
    let want = (file["verbs"] as! [String: Any]).keys.sorted()
    #expect(want.count >= 40, "the vocabulary file is not vacuous: \(want.count)")
    #expect(got == want)
}

/// A3b slice 2 in Swift, the twin of Rust's `op_case_observation`: what one
/// operations corpus case does, as an agent would observe it — the document it
/// leaves and each op's result class (`Ok` or the error class name). It calls
/// `opApply` directly, not `applyFixtureOp`, which asserts `expected_error`.
private func opCaseObservation(_ tc: [String: Any]) -> (String, [String]) {
    let doc: Document
    if let name = tc["setup_test_json"] as? String {
        doc = testJsonToDocument(readFixture("expected/\(name)"))
    } else {
        doc = svgToDocument(readFixture("svg/\(tc["setup_svg"] as! String)"))
    }
    let model = Model(document: doc)
    let controller = Controller(model: model)
    var results: [String] = []
    func run(_ op: [String: Any]) {
        results.append(opApply(model, controller, op)?.className ?? "Ok")
    }
    if let txns = tc["txns"] as? [[String: Any]] {
        for txn in txns {
            model.beginTxn()
            for op in (txn["ops"] as! [[String: Any]]) { run(op) }
            model.commitTxn()
        }
    } else {
        model.beginTxn()
        for op in (tc["ops"] as! [[String: Any]]) { run(op) }
        model.commitTxn()
    }
    return (documentToTestJson(model.document), results)
}

/// The JSON Schema type name of a decoded corpus value, as Rust's
/// `json_type_name`. JSONSerialization decodes a JSON boolean as an NSNumber
/// too, so the boolean test reads its CF type, never `is Bool`.
private func jsonTypeName(_ v: Any) -> String {
    switch v {
    case is NSNull: return "null"
    case let n as NSNumber: return CFGetTypeID(n) == CFBooleanGetTypeID() ? "boolean" : "number"
    case is String: return "string"
    case is [Any]: return "array"
    case is [String: Any]: return "object"
    default: return "unknown:\(type(of: v))"
    }
}

/// A3b slice 2 in Swift: re-derive `operations/op_arguments.json` from the
/// corpus, by the same drop-one-key rule as Rust's `derive_op_arguments`, and
/// require it to equal the committed file — so Swift agrees with Rust on every
/// witnessed argument. The fixture list is derived from disk exactly as Rust's
/// `operation_fixtures()` derives it. The comparison is STRUCTURAL (verbs, keys,
/// states), because two JSON writers do not share a byte format.
@Test func opArgumentsFileMatchesTheCorpus() throws {
    let file = try JSONSerialization.jsonObject(with: Data(readFixture("operations/op_arguments.json").utf8)) as! [String: Any]
    let vocab = try JSONSerialization.jsonObject(with: Data(readFixture("operations/op_vocabulary.json").utf8)) as! [String: Any]
    let verbs = Set((vocab["verbs"] as! [String: Any]).keys)
    let harnessKeys = Set(file["harness_keys"] as! [String])
    let dir = (fixturesPath() as NSString).appendingPathComponent("operations")
    let fixtures = try FileManager.default.contentsOfDirectory(atPath: dir)
        .filter { $0.hasSuffix(".json") && !$0.hasSuffix("_expected.json") }
        .filter { readFixture("operations/\($0)").contains("\"expected_json\"") }
        .sorted()
    var args: [String: [String: Bool]] = [:]
    var liveHarness: [String] = []
    var types: [String: [String: Set<String>]] = [:]
    var cases = 0, instances = 0
    for fixture in fixtures {
        let tests = try JSONSerialization.jsonObject(with: Data(readFixture("operations/\(fixture)").utf8)) as! [[String: Any]]
        for tc in tests {
            cases += 1
            let base = opCaseObservation(tc)
            // Every op location, as (txn index or nil, op index).
            var locs: [(Int?, Int)] = []
            if let txns = tc["txns"] as? [[String: Any]] {
                for (ti, txn) in txns.enumerated() {
                    for oi in 0..<(txn["ops"] as! [[String: Any]]).count { locs.append((ti, oi)) }
                }
            } else {
                for oi in 0..<(tc["ops"] as! [[String: Any]]).count { locs.append((nil, oi)) }
            }
            for (ti, oi) in locs {
                let op: [String: Any] = ti.map { ((tc["txns"] as! [[String: Any]])[$0]["ops"] as! [[String: Any]])[oi] }
                    ?? (tc["ops"] as! [[String: Any]])[oi]
                guard let verb = op["op"] as? String, verbs.contains(verb) else { continue }
                instances += 1
                if args[verb] == nil { args[verb] = [:] }  // a verb with no keys still has an (empty) entry
                if types[verb] == nil { types[verb] = [:] }
                // Types only from ops expected to SUCCEED (no harness key), as in Rust.
                let expectsSuccess = !harnessKeys.contains { op[$0] != nil }
                for (k, v) in op where k != "op" && expectsSuccess && !harnessKeys.contains(k) {
                    types[verb, default: [:]][k, default: []].insert(jsonTypeName(v))
                }
                for k in op.keys where k != "op" {
                    var dropped = op
                    dropped.removeValue(forKey: k)
                    var m = tc
                    if let ti {
                        var txns = tc["txns"] as! [[String: Any]]
                        var ops = txns[ti]["ops"] as! [[String: Any]]
                        ops[oi] = dropped
                        txns[ti]["ops"] = ops
                        m["txns"] = txns
                    } else {
                        var ops = tc["ops"] as! [[String: Any]]
                        ops[oi] = dropped
                        m["ops"] = ops
                    }
                    let after = opCaseObservation(m)
                    let changed = after.0 != base.0 || after.1 != base.1
                    if harnessKeys.contains(k) {
                        if changed { liveHarness.append("\(verb).\(k)") }
                    } else {
                        args[verb, default: [:]][k] = (args[verb]?[k] ?? false) || changed
                    }
                }
            }
        }
    }
    // FAIL CLOSED, with Rust's floors: an empty derivation agrees with nothing.
    #expect(cases >= 100 && instances >= 300 && args.count >= 40,
        "op-argument derivation read \(cases) case(s), \(instances) op instance(s), \(args.count) verb(s)")
    #expect(liveHarness.isEmpty, "a HARNESS key changed what opApply does: \(liveHarness)")
    let derived = args.mapValues { $0.mapValues { $0 ? "witnessed" : "inert" } }
    let committed = (file["arguments"] as! [String: [String: String]])
    for verb in Set(derived.keys).union(committed.keys).sorted() where derived[verb] != committed[verb] {
        Issue.record("op_arguments.json disagrees with Swift for `\(verb)`: file \(committed[verb].map { "\($0)" } ?? "absent"), Swift \(derived[verb].map { "\($0)" } ?? "absent")")
    }
    let committedTypes = (file["argument_types"] as! [String: [String: [String]]])
    let derivedTypes = types.mapValues { $0.mapValues { $0.sorted() } }
    for verb in Set(derivedTypes.keys).union(committedTypes.keys).sorted() where derivedTypes[verb] != committedTypes[verb] {
        Issue.record("op_arguments.json argument_types disagree with Swift for `\(verb)`: file \(committedTypes[verb].map { "\($0)" } ?? "absent"), Swift \(derivedTypes[verb].map { "\($0)" } ?? "absent")")
    }
    let noInstance = verbs.filter { derived[$0] == nil }.sorted()
    #expect(noInstance == (file["verbs_with_no_corpus_instance"] as! [String]))
}

/// A3b slice 3 in Swift, the twin of Rust's `propose_declares_each_ops_arguments`:
/// `ops.items` carries one `anyOf` branch per declared verb, `op` as a `const`,
/// the other properties exactly `op_arguments.json`'s keys for that verb, typed
/// with its `argument_types`; nothing `required`. Read from the FILES.
@Test func mcpProposeDeclaresEachOpsArguments() throws {
    let out = McpSession(model: Model(document: Document(layers: [Layer(children: [])], artboards: [])))
        .handle(#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#)
    let msg = try JSONSerialization.jsonObject(with: Data(out[0].utf8)) as! [String: Any]
    let tools = (msg["result"] as! [String: Any])["tools"] as! [[String: Any]]
    let propose = tools.first { $0["name"] as? String == "propose" }!
    let ops = ((propose["inputSchema"] as! [String: Any])["properties"] as! [String: Any])["ops"] as! [String: Any]
    let branches = (ops["items"] as! [String: Any])["anyOf"] as? [[String: Any]] ?? []
    let vocab = try JSONSerialization.jsonObject(with: Data(readFixture("operations/op_vocabulary.json").utf8)) as! [String: Any]
    let file = try JSONSerialization.jsonObject(with: Data(readFixture("operations/op_arguments.json").utf8)) as! [String: Any]
    let verbs = (vocab["verbs"] as! [String: Any]).keys.sorted()
    let types = file["argument_types"] as! [String: [String: [String]]]
    #expect(verbs.count >= 40, "the vocabulary file is not vacuous: \(verbs.count)")
    #expect(branches.count == verbs.count, "one branch per declared verb: \(branches.count)")
    var typed = 0
    for verb in verbs {
        guard let b = branches.first(where: { (($0["properties"] as? [String: Any])?["op"] as? [String: Any])?["const"] as? String == verb })
        else { Issue.record("no branch for `\(verb)`"); continue }
        #expect(b["required"] == nil, "`\(verb)`: no argument is required")
        let props = b["properties"] as! [String: Any]
        let want = types[verb] ?? [:]
        #expect(Set(props.keys).subtracting(["op"]) == Set(want.keys), "`\(verb)`: the branch's keys are the file's")
        for (k, ts) in want {
            let got = (props[k] as? [String: Any])?["type"]
            if ts.count == 1 {
                #expect(got as? String == ts[0], "`\(verb).\(k)`'s type")
            } else {
                #expect(got as? [String] == ts, "`\(verb).\(k)`'s types")
            }
            typed += 1
        }
    }
    #expect(typed >= 100, "the branches typed only \(typed) argument(s)")
}

/// A4 (i), the transport conformance corpus: every case of
/// `operations/mcp_exchanges.json` replayed through `McpSession`, the twin of
/// Rust's `mcp_exchanges`.
@Test func mcpExchanges() throws {
    let json = readFixture("operations/mcp_exchanges.json")
    let file = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [String: Any]
    let cases = file["cases"] as! [[String: Any]]
    #expect(cases.count >= 8, "mcp_exchanges has \(cases.count) cases")
    for c in cases {
        let name = c["name"] as! String
        let doc = svgToDocument(readFixture("svg/\(c["setup_svg"] as! String)"))
        let settled = try JSONSerialization.jsonObject(with: Data(documentToTestJson(doc).utf8))
        let session = McpSession(model: Model(document: doc))
        for (i, step) in (c["steps"] as! [[String: Any]]).enumerated() {
            var out: [String]
            if let msg = step["client"] {
                out = session.handle(mcpCanonical(msg))
            } else {
                let pid = step["proposal"] as? String ?? ""
                switch step["artist"] as! String {
                case "accept": out = session.artistAccept(pid)
                case "reject": out = session.artistReject(pid)
                case "undo": out = session.artistUndo()
                case "edit":
                    let ops = step["ops"] as! [[String: Any]]
                    out = session.artistEdit { m in
                        let ctl = Controller(model: m)
                        for op in ops { if let e = opApply(m, ctl, op) { Issue.record("\(name): an edit op failed: \(e)") } }
                    }
                default: Issue.record("\(name): unknown artist act"); out = []
                }
            }
            let got = out.map { try! JSONSerialization.jsonObject(with: Data($0.utf8)) }
            let want = step["expect"] as! [Any]
            #expect(want.count == got.count, "\(name) step \(i): outgoing count; got \(out)")
            for (k, (w, g)) in zip(want, got).enumerated() { mcpMatch(w, g, settled, "\(name) step \(i) message \(k)") }
        }
    }
}

/// A3b, at runtime, the twin of Rust's `op_vocabulary_tests`: every verb
/// `operations/op_vocabulary.json` declares reaches an arm of `opApply` (its
/// error, if any, is about its arguments, never `unknownVerb`), and a verb the
/// file does not declare is `unknownVerb`.
@Test func opVocabularyEveryDeclaredVerbReachesAnArm() throws {
    let json = readFixture("operations/op_vocabulary.json")
    let file = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [String: Any]
    let verbs = (file["verbs"] as! [String: Any]).keys.sorted()
    #expect(verbs.count >= 40, "the vocabulary file is not vacuous: \(verbs.count)")
    for v in verbs {
        let model = Model(document: Document(layers: [Layer(children: [])], artboards: []))
        let controller = Controller(model: model)
        if case .unknownVerb = opApply(model, controller, ["op": v]) {
            Issue.record("\(v) is declared and opApply does not know it")
        }
    }
    let model = Model(document: Document(layers: [Layer(children: [])], artboards: []))
    let r = opApply(model, Controller(model: model), ["op": "zz_not_a_verb"])
    if case .unknownVerb = r {} else { Issue.record("the control: an undeclared verb is refused, got \(String(describing: r))") }
}

@Test func proposalLaws() throws {
    let json = readFixture("operations/proposal_laws.json")
    let cases = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [[String: Any]]
    // Anti-vacuity: the law file is not empty, and every case below asserts.
    #expect(cases.count >= 8, "proposal_laws.json has \(cases.count) cases, expected >= 8")
    for tc in cases {
        let name = tc["name"] as! String
        let setup = tc["setup_svg"] as! String
        let (model, refused) = runProposalSteps(setup, tc["steps"] as! [[String: Any]])
        let (hand, handRefused) = runProposalSteps(setup, tc["equals_steps"] as! [[String: Any]])
        #expect(handRefused.isEmpty, "\(name): equals_steps must not refuse")
        // A pending proposal's canvas and journal are compared against
        // different step lists (`journal_equals_steps` when given).
        let journalRef = runProposalSteps(
            setup, (tc["journal_equals_steps"] ?? tc["equals_steps"]) as! [[String: Any]]).0

        #expect(documentToTestJson(model.document) == documentToTestJson(hand.document),
                "\(name): document differs from equals_steps")
        #expect(journalWithoutActors(model) == journalWithoutActors(journalRef),
                "\(name): journal differs from its reference steps (actors blanked)")
        let actors = model.journal[0..<model.journalHeadValue].map { $0.actor }
        #expect(actors == (tc["expect_actors"] as! [String]), "\(name): journal actors")
        #expect(refused == (tc["expect_refused"] as! [String]), "\(name): refused calls")
        let wantPending = (tc["expect_pending"] as? [String])?.first
        #expect(model.pendingProposalId == wantPending, "\(name): pending proposal")

        // checkpoint_equivalence, extended: the journal replays to the
        // document WITHOUT the preview (a preview is not history).
        let replayed = replayJournal(readFixture("svg/\(setup)"), model.journal, model.journalHeadValue)
        #expect(replayed == documentToTestJson(model.documentWithoutPreview),
                "\(name): checkpoint_equivalence (journal replay vs the un-previewed document)")
    }
}

/// OP_LOG.md §10 item 4: the journal's causal/merge metadata serializes
/// byte-identically across apps (deterministic txn-N counter + parent edge).
/// Runs BOTH the base txn_metadata fixture and the txn_labels fixture
/// (OP_LOG.md Increment 3a: a transaction `label` stamps a version onto the
/// committed txn so the label serializes into the journal artifact).
@Test func journalTxnMetadata() throws {
    for fixture in ["operations/txn_metadata.json", "operations/txn_labels.json", "operations/txn_move_elements.json"] {
        let json = readFixture(fixture)
        let tests = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [[String: Any]]
        for tc in tests {
            let svg = readFixture("svg/\(tc["setup_svg"] as! String)")
            let model = Model(document: svgToDocument(svg))
            let controller = Controller(model: model)
            for txn in (tc["txns"] as! [[String: Any]]) {
                model.beginTxn()
                if let n = txn["name"] as? String { model.nameTxn(n) }
                for op in (txn["ops"] as! [[String: Any]]) {
                    applyFixtureOp(model, controller, op)
                }
                model.commitTxn()
                // Increment 3a: stamp the label onto the committed transaction.
                if let label = txn["label"] as? String {
                    model.labelVersion(label)
                }
            }
            let actual = journalToTestJson(model.journal)
            let expected = readFixture("operations/\(tc["expected_journal_json"] as! String)")
                .trimmingCharacters(in: .whitespacesAndNewlines)
            #expect(actual == expected, "journal JSON mismatch for \(fixture)")
        }
    }
}

// MARK: - Coalescing at the commit (OP_LOG.md §9 follow-up)
//
// `Model.commitTxn` folds ADJACENT move transactions of one selection, under one
// name, into ONE summed-delta translate and one undo step. A run of nudges is
// the live case; a drag's frames were too until a gesture held its transaction
// to the release (row 526), and these fixtures still spell the frames that way.
// The txns-form below commits each frame SEPARATELY, so the SECOND commit
// triggers coalescing into the first. Mirrors the Rust cross_language_test.rs
// registrations.

/// The dx/dy of a journal transaction's LAST op (the move being summed).
private func lastOpDelta(_ txn: Transaction) -> (Double, Double) {
    let op = txn.ops.last!
    return (
        (op.params["dx"] as? NSNumber)?.doubleValue ?? 0.0,
        (op.params["dy"] as? NSNumber)?.doubleValue ?? 0.0
    )
}

/// Drive a coalescing fixture (txns-form, each frame committed separately) and
/// assert the post-coalesce journal shape + undo-step lock-step:
///  - the journal collapsed to `expect_journal_txns` transactions;
///  - the tip txn's op list is `expect_journal_ops` long (when declared);
///  - the tip txn's last move op carries the SUMMED delta (when declared);
///  - the undo stack and journal cursor are in lock-step
///    (`journalHead == expect_undo_steps`), and undoing exactly that many times
///    drains both back to the origin (`canUndo` false, `journalHead == 0`) — i.e.
///    ONE undo reverts a whole coalesced drag. Mirrors Rust `assert_drag_coalesce`.
private func assertDragCoalesce(_ tc: [String: Any]) {
    let name = tc["name"] as! String
    let svg = readFixture("svg/\(tc["setup_svg"] as! String)")
    let model = Model(document: svgToDocument(svg))
    let controller = Controller(model: model)
    for txn in (tc["txns"] as! [[String: Any]]) {
        model.beginTxn()
        if let n = txn["name"] as? String { model.nameTxn(n) }
        for op in (txn["ops"] as! [[String: Any]]) {
            applyFixtureOp(model, controller, op)
        }
        model.commitTxn()
    }

    let expectTxns = corpusInt(tc["expect_journal_txns"])!
    #expect(model.journal.count == expectTxns,
        "[\(name)] journal txn count: expected \(expectTxns), got \(model.journal.count)")

    if let ops = corpusInt(tc["expect_journal_ops"]) {
        let tip = model.journal.last!
        #expect(tip.ops.count == ops,
            "[\(name)] tip txn op count: expected \(ops), got \(tip.ops.count)")
    }
    if let dx = corpusNumber(tc["expect_last_move_dx"]) {
        let dy = corpusNumber(tc["expect_last_move_dy"]) ?? 0.0
        let (gdx, gdy) = lastOpDelta(model.journal.last!)
        #expect(gdx == dx && gdy == dy,
            "[\(name)] summed delta: expected (\(dx),\(dy)), got (\(gdx),\(gdy))")
    }

    // Undo-step lock-step: journal cursor == undo depth == declared steps.
    let steps = corpusInt(tc["expect_undo_steps"])!
    #expect(model.journalHeadValue == steps,
        "[\(name)] journalHead (== undo steps): expected \(steps), got \(model.journalHeadValue)")
    for i in 0..<steps {
        #expect(model.canUndo, "[\(name)] expected to undo step \(i)")
        model.undo()
    }
    #expect(!model.canUndo,
        "[\(name)] after \(steps) undos the undo stack must be empty (lock-step)")
    #expect(model.journalHeadValue == 0,
        "[\(name)] after \(steps) undos the journal cursor must be at the origin")
}

/// (a)/(c)-twin coalescing pins + (c)-via-name/copy break pins, driven from the
/// shared `drag_coalesce.json` fixture (txns-form, cross-language). Mirrors Rust
/// `drag_coalesce`.
@Test func dragCoalesce() throws {
    let json = readFixture("operations/drag_coalesce.json")
    let tests = try JSONSerialization.jsonObject(
        with: json.data(using: .utf8)!) as! [[String: Any]]
    for tc in tests {
        assertDragCoalesce(tc)
    }
}

/// (b) NET-ZERO whole-drag: a same-name same-target run that sums to (0,0) AND
/// round-trips the document leaves NO journal entry and NO undo step.
///
/// The selection is pre-established OUT OF BAND (non-undoable
/// `Controller.selectRect`, journaling nothing) so the two move frames are the
/// ONLY journaled transactions — and after the net-zero drop the journal is
/// genuinely EMPTY and the document is byte-identical to pre-drag. Mirrors Rust
/// `drag_coalesce_net_zero`.
@Test func dragCoalesceNetZero() {
    let setup = readFixture("svg/eye.svg")
    let model = Model(document: svgToDocument(setup))
    let controller = Controller(model: model)

    // Pre-select the eye out of band (no journal entry, no undo step).
    controller.selectRect(x: -5.0, y: -5.0, width: 55.0, height: 55.0, extend: false)
    let preDrag = documentToTestJson(model.document)
    #expect(model.journal.isEmpty, "out-of-band select must not journal")
    #expect(!model.canUndo, "out-of-band select must not push an undo step")

    // Frame 1: move dx:5 (commits one txn into the empty journal).
    model.beginTxn()
    model.nameTxn("selection on_mousemove")
    applyFixtureOp(model, controller, ["op": "move_selection", "dx": 5, "dy": 0])
    model.commitTxn()
    #expect(model.journal.count == 1, "frame 1 journals one txn")
    #expect(model.canUndo, "frame 1 pushes one undo step")

    // Frame 2: move dx:-5 (same name, same target) -> net (0,0) round-trip.
    model.beginTxn()
    model.nameTxn("selection on_mousemove")
    applyFixtureOp(model, controller, ["op": "move_selection", "dx": -5, "dy": 0])
    model.commitTxn()

    #expect(model.journal.isEmpty,
        "net-zero whole-drag must leave NO journal entry, got \(model.journal.count) txns")
    #expect(model.journalHeadValue == 0, "net-zero whole-drag leaves cursor at origin")
    #expect(!model.canUndo,
        "net-zero whole-drag must leave NO undo step (no-op rule across the run)")
    #expect(documentToTestJson(model.document) == preDrag,
        "net-zero whole-drag must restore the pre-drag document byte-for-byte")
}

/// (c) TARGET break (predicate c proper): two ADJACENT single-op move frames
/// whose target sets differ do NOT coalesce. The selection is changed OUT OF
/// BAND between the frames (so each frame is a single-op move txn, isolating the
/// target-mismatch predicate from the op-count predicate), proving the run
/// breaks and stays TWO distinct undo steps. Mirrors Rust
/// `drag_coalesce_target_break`.
@Test func dragCoalesceTargetBreak() {
    let setup = readFixture("svg/two_ided_rects.svg")
    let model = Model(document: svgToDocument(setup))
    let controller = Controller(model: model)

    // Select element "a" (path [0,0]) out of band.
    controller.setSelection([ElementSelection.all([0, 0])])

    // Frame 1: move "a".
    model.beginTxn()
    model.nameTxn("selection on_mousemove")
    applyFixtureOp(model, controller, ["op": "move_selection", "dx": 5, "dy": 0])
    model.commitTxn()
    #expect(model.journal.count == 1)
    #expect(model.journal[0].ops[0].targets == ["a"], "frame 1 targets element a")

    // Change selection to "b" (path [0,1]) out of band — a DIFFERENT target.
    controller.setSelection([ElementSelection.all([0, 1])])

    // Frame 2: a single-op move on "b". Same name, same verb, but the target set
    // differs ([a] vs [b]) -> predicate (c) fails -> NO coalesce.
    model.beginTxn()
    model.nameTxn("selection on_mousemove")
    applyFixtureOp(model, controller, ["op": "move_selection", "dx": 7, "dy": 0])
    model.commitTxn()

    #expect(model.journal.count == 2,
        "different target must NOT coalesce -> two distinct txns")
    #expect(model.journal[1].ops[0].targets == ["b"], "frame 2 targets element b")
    #expect(model.journalHeadValue == 2, "two distinct undo steps (lock-step)")
    // Both moves are single-op, single-target additive translates of the SAME
    // verb/name — only the TARGET differs — so this isolates predicate (c) from
    // the op-count and verb predicates.
    let (dx0, _) = lastOpDelta(model.journal[0])
    let (dx1, _) = lastOpDelta(model.journal[1])
    #expect(dx0 == 5.0 && dx1 == 7.0,
        "deltas stay separate (5 and 7), not summed")
}

/// (guard) TIP guard (predicate `journalHead == opJournal.count`): a coalescable
/// move frame committed AFTER an undo — when the journal cursor sits BEHIND the
/// tip (`journalHead < count`) — must NOT merge into the about-to-be-truncated
/// redo tail. It must take the normal truncate/append path: the redo tail is
/// discarded and the new frame lands as its OWN txn with its OWN delta (never
/// summed into the stale tail).
///
/// This is the ONLY test that drives `commitTxn` with `journalHead < count` for a
/// coalescable move, so it is the sole signal for the TIP guard: without it,
/// regressing the guard is invisible to the suite because the merge target is
/// unconditionally `opJournal.last` — a regressed guard would silently fuse this
/// frame's delta into a redo-tail txn that is about to be truncated, corrupting
/// history. Mirrors Rust `drag_coalesce_post_undo_no_merge`.
@Test func dragCoalescePostUndoNoMerge() {
    let setup = readFixture("svg/two_ided_rects.svg")
    let model = Model(document: svgToDocument(setup))
    let controller = Controller(model: model)

    // Select element "a" (path [0,0]) out of band (no journal entry).
    controller.setSelection([ElementSelection.all([0, 0])])

    // Frame 1: a coalescable move (dx:5). Commits one txn at the tip.
    model.beginTxn()
    model.nameTxn("selection on_mousemove")
    applyFixtureOp(model, controller, ["op": "move_selection", "dx": 5, "dy": 0])
    model.commitTxn()
    #expect(model.journal.count == 1, "frame 1 journals one txn")
    #expect(model.journalHeadValue == 1, "cursor at the tip after frame 1")

    // Undo frame 1: cursor moves BEHIND the tip (journalHead 0 < count 1) and a
    // redo entry is staged. This is the guard's scenario.
    model.undo()
    #expect(model.journalHeadValue == 0, "undo moved the cursor behind the tip")
    #expect(model.journal.count == 1, "the undone txn is still the redo tail")
    #expect(model.canRedo, "frame 1 is available to redo")

    // Frame 2: a SAME name / SAME target / SAME verb coalescable move (dx:11) —
    // every predicate (a)-(e) holds EXCEPT the TIP guard, which fails
    // (journalHead 0 != count 1). So it must NOT coalesce: the normal path
    // truncates the redo tail and appends frame 2 as its own txn.
    model.beginTxn()
    model.nameTxn("selection on_mousemove")
    applyFixtureOp(model, controller, ["op": "move_selection", "dx": 11, "dy": 0])
    model.commitTxn()

    // Normal truncate/append ran: redo tail discarded, frame 2 appended fresh.
    #expect(model.journal.count == 1,
        "post-undo frame must truncate+append (one txn), NOT merge into the redo tail")
    #expect(model.journalHeadValue == 1, "cursor advanced to the new tip (lock-step)")
    #expect(!model.canRedo, "a new edit discards the redo tail")
    // The decisive guard signal: the surviving txn carries frame 2's delta ALONE
    // (11), never frame 1's (5) summed in (16). A regressed guard would have
    // merged into the stale tail and produced 16.
    let (dx, _) = lastOpDelta(model.journal[0])
    #expect(dx == 11.0,
        "surviving txn carries frame 2's delta alone (11), not summed with the discarded tail (would be 16) — proves the TIP guard blocked the merge")
    // And undoing the single surviving step drains the journal in lock-step.
    model.undo()
    #expect(model.journalHeadValue == 0, "one undo drains the single post-undo step")
    #expect(!model.canUndo, "no further undo steps")
}

// MARK: - Production op-capture (OP_LOG.md §9, Increment 3b-B)

/// Canonical JSON of the Transaction journal in the production-capture shape
/// (name + ops{op, params, targets}, NO txn_id). Distinct from
/// `journalToTestJson`: this pins the PARAM-TRANSLATION result (the marquee
/// corners x1=-5,y1=-5,x2=50,y2=50 normalize to x=-5,y=-5,width=55,height=55,
/// extend=false), so it emits each op's full `{op, params, targets}` with
/// `params` sorted-key + fixed-float canonicalized exactly like
/// `documentToTestJson` (via `canonicalRecordedValue`).
///
/// `txn_id` is EXCLUDED — it is a live-entropy seam, non-deterministic per-app,
/// so it can never be byte-shared. The redundant `"op"` key inside the recorded
/// `params` (opApply records the full op dict, verb included) is STRIPPED — the
/// verb already lives in the op-level `op` field. `actor`/`parent`/`lamport` are
/// OMITTED: this serializer pins only what the production-capture goldens are
/// about (the translated ops + the action name). Mirrors Rust
/// `production_journal_to_test_json`.
private func productionJournalToTestJson(_ journal: [Transaction]) -> String {
    func opt(_ s: String?) -> String { s.map { "\"\($0)\"" } ?? "null" }
    let txns = journal.map { (t: Transaction) -> String in
        let ops = t.ops.map { (o: PrimitiveOp) -> String in
            // Strip the redundant top-level "op" key from params.
            var params = o.params
            params.removeValue(forKey: "op")
            let targets = o.targets.map { "\"\($0)\"" }.joined(separator: ",")
            return "{\"op\":\"\(o.op)\",\"params\":\(canonicalRecordedValue(params))," +
                "\"targets\":[\(targets)]}"
        }.joined(separator: ",")
        return "{\"name\":\(opt(t.name)),\"ops\":[\(ops)]}"
    }.joined(separator: ",")
    return "[\(txns)]"
}

/// Canonical JSON of an evaluated polygon set (a list of rings, each a list of
/// (x,y) points), using the SAME fixed-float canonicalization as
/// `documentToTestJson` so the re-derived geometry golden is byte-shareable.
/// Mirrors Rust `polygon_set_to_test_json`.
private func polygonSetToTestJson(_ ps: BoolPolygonSet) -> String {
    let rings = ps.map { (ring: BoolRing) -> String in
        let pts = ring.map { (pt: (Double, Double)) -> String in
            "[\(canonicalRecordedValue(pt.0)),\(canonicalRecordedValue(pt.1))]"
        }.joined(separator: ",")
        return "[\(pts)]"
    }.joined(separator: ",")
    return "[\(rings)]"
}

/// Build the fresh Model a production-capture fixture's `setup_svg` defines.
private func productionModel(_ fixture: [String: Any]) -> Model {
    let svgPath = fixture["setup_svg"] as! String
    let svg = readFixture(svgPath)
    return Model(document: svgToDocument(svg))
}

/// Run every `runEffects` batch a production-capture fixture defines through the
/// REAL production interpreter, stamping the fixture's `action_name`.
///
/// Supports both fixture shapes:
///   - `effect_batch: [...]` — ONE runEffects call (the eye_demo
///     select→copy→move demonstration, committing one named transaction).
///   - `frames: [[...], [...]]` — MULTIPLE separate runEffects calls (the
///     drag-frame-hole closure: frame 1 = snapshot+select+translate, frame 2 =
///     a BARE translate with NO snapshot). Each frame is a distinct batch, so
///     each commits its own named transaction — the one scenario the test-path
///     operations corpus structurally cannot reach.
/// Mirrors Rust `run_production_batches`.
private func runProductionBatches(_ fixture: [String: Any], _ model: Model) {
    let actionName = fixture["action_name"] as? String
    let store = StateStore()
    let platformEffects = buildYamlToolEffects(model: model)
    func runBatch(_ effects: [Any]) {
        runEffects(effects, ctx: [:], store: store,
                   platformEffects: platformEffects,
                   model: model, actionName: actionName)
    }
    if let batch = fixture["effect_batch"] as? [Any] {
        runBatch(batch)
    } else if let frames = fixture["frames"] as? [[Any]] {
        for frame in frames { runBatch(frame) }
    } else {
        Issue.record("production-capture fixture has neither effect_batch nor frames")
    }
}

/// Re-derive the recorded element's output against the EDITED source and return
/// its canonical polygon-set JSON.
///
/// Lifts the LAST committed transaction's op segment (the production journal
/// segment), runs `captureRecipe` to normalize it into an input-addressed
/// recipe, wraps it in a `RecordedElem`, then `evaluateWith` it over a resolver
/// that returns the EDITED source (the fixture's `recorded.edit_source` applies
/// a textual SVG edit). The SVG px→pt unit conversion (96/72 = ×0.75) bakes into
/// the re-derived bbox: editing the source `eye` to x=100 (px) maps to x=75 (pt)
/// with w=10px→7.5pt; copy(dx=0)+translate(+50) → the derived bbox spans x in
/// [125, 132.5] (pt). Mirrors Rust `rederive_recorded_output`.
private func rederiveRecordedOutput(_ fixture: [String: Any], _ journal: [Transaction]) -> String {
    let segment = journal.last!.ops
    let (recipe, inputs) = captureRecipe(segment)
    let recorded = RecordedElem(
        ops: recipe, inputs: inputs.map { ElementRef($0) }, name: nil, id: "rec")

    // Apply the fixture's edit to the source SVG, parse, and resolve the edited
    // element by id. Mirror the effects.rs proof's textual edit (replace
    // `x="0" y="0"` → `x="100" y="0"`) so the parse is identical to Rust.
    let rec = fixture["recorded"] as! [String: Any]
    let edit = rec["edit_source"] as! [String: Any]
    let editId = edit["id"] as! String
    let newX = corpusInt((edit["set"] as! [String: Any])["x"])!
    let svg = readFixture(fixture["setup_svg"] as! String)
    let editedSvg = svg.replacingOccurrences(
        of: "x=\"0\" y=\"0\"", with: "x=\"\(newX)\" y=\"0\"")
    let editedDoc = svgToDocument(editedSvg)
    // The edited source is layers[0].children[0].
    let editedEl = editedDoc.getElement([0, 0])

    struct OneResolver: ElementResolver {
        let id: String
        let el: Element
        func resolve(_ ref: ElementRef) -> Element? {
            ref.id == id ? el : nil
        }
    }
    let resolver = OneResolver(id: editId, el: editedEl)
    var visiting: VisitSet = []
    let ps = rings(recorded.evaluateWith(resolver, &visiting))
    return polygonSetToTestJson(ps)
}

/// Reusable production-capture harness (OP_LOG.md §9, Increment 3b-B). Loads the
/// fixture, drives the REAL `runEffects` over `setup_svg`, then asserts:
///  (a) `productionJournalToTestJson` == `expected_journal_json` (pins the
///      translated ops + the action name);
///  (b) the `checkpoint_equivalence` replay (OP_LOG.md §6): replaying the journal
///      ops via `opApply` from `setup_svg` is byte-identical BOTH to
///      `expected_document_json` AND to the live snapshot-path document;
///  (c) the recorded re-derivation (when the fixture declares `recorded`) ==
///      `expected_output_json`;
///  (d) a SCOPED completeness assert (OP_LOG.md §9): EVERY committed production
///      transaction's `ops` is non-empty (the production path here MUST emit ops
///      — NOT a global commit_txn invariant). Mirrors Rust
///      `run_production_batch_fixture`.
private func runProductionBatchFixture(_ fixturePath: String) {
    let json = readFixture(fixturePath)
    let fx = try! JSONSerialization.jsonObject(
        with: json.data(using: .utf8)!) as! [String: Any]
    let name = (fx["name"] as? String) ?? fixturePath

    // Drive the REAL production interpreter.
    let model = productionModel(fx)
    runProductionBatches(fx, model)

    // (a) journal serialization == golden.
    let actualJournal = productionJournalToTestJson(model.journal)
    let expectedJournal = readFixture(fx["expected_journal_json"] as! String)
        .trimmingCharacters(in: .whitespacesAndNewlines)
    if actualJournal != expectedJournal {
        print("=== EXPECTED journal (\(name)) ===\n\(expectedJournal)")
        print("=== ACTUAL journal (\(name)) ===\n\(actualJournal)")
    }
    #expect(actualJournal == expectedJournal,
        "production-capture journal JSON mismatch for '\(name)'")

    // Snapshot-path document (the live result of runEffects).
    let snapshotDoc = documentToTestJson(model.document)

    // (b) checkpoint_equivalence: replay the WHOLE journal via opApply from a
    // fresh setup, byte-compare to BOTH the expected_document golden AND the
    // live snapshot-path document.
    let replay = productionModel(fx)
    let replayController = Controller(model: replay)
    for txn in model.journal {
        for op in txn.ops {
            // S3: journals only contain succeeded ops, so replay must succeed.
            let result = opApply(replay, replayController, op.params)
            #expect(result == nil,
                "journal replay: op '\(op.op)' errored (\(String(describing: result)))")
        }
    }
    let replayDoc = documentToTestJson(replay.document)
    let expectedDoc = readFixture(fx["expected_document_json"] as! String)
        .trimmingCharacters(in: .whitespacesAndNewlines)
    if replayDoc != snapshotDoc {
        print("=== checkpoint_equivalence GATE FAILED (\(name)) ===")
        print("--- snapshot path ---\n\(snapshotDoc)")
        print("--- journal replay ---\n\(replayDoc)")
    }
    #expect(replayDoc == snapshotDoc,
        "checkpoint_equivalence: journal replay != snapshot path for '\(name)'")
    if replayDoc != expectedDoc {
        print("=== EXPECTED doc (\(name)) ===\n\(expectedDoc)")
        print("=== ACTUAL doc (\(name)) ===\n\(replayDoc)")
    }
    #expect(replayDoc == expectedDoc,
        "production-capture document JSON mismatch for '\(name)'")

    // (c) recorded re-derivation against the edited source == golden.
    if let rec = fx["recorded"] as? [String: Any] {
        let actualOut = rederiveRecordedOutput(fx, model.journal)
        let expectedOut = readFixture(rec["expected_output_json"] as! String)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if actualOut != expectedOut {
            print("=== EXPECTED rederived (\(name)) ===\n\(expectedOut)")
            print("=== ACTUAL rederived (\(name)) ===\n\(actualOut)")
        }
        #expect(actualOut == expectedOut,
            "production-capture re-derivation mismatch for '\(name)'")
    }

    // (d) scoped completeness assert: every committed production transaction
    // emits ops (the production path here is NOT named-but-op-less).
    #expect(!model.journal.isEmpty,
        "production batch committed at least one transaction (\(name))")
    for (i, txn) in model.journal.enumerated() {
        #expect(!txn.ops.isEmpty,
            "production txn \(i) emits ops (3b-B completeness, \(name))")
    }
}

/// Production op-capture eye demo (OP_LOG.md §9): marquee-select → copy → move,
/// driven through the REAL runEffects, pins the translated journal, the
/// checkpoint-equivalent document, and the live re-derivation. Mirrors Rust
/// `production_capture_eye_demo`.
@Test func productionCaptureEyeDemo() {
    runProductionBatchFixture("production_capture/eye_demo.json")
}

/// Production op-capture drag-frame-hole closure (OP_LOG.md §9): two SEPARATE
/// runEffects batches — frame 1 (snapshot+select+translate) and a BARE frame 2
/// (translate, NO snapshot) — both commit NAMED transactions that journal their
/// move_selection op. The one scenario the test-path operations corpus
/// structurally cannot reach. Mirrors Rust
/// `production_capture_eye_demo_bare_frame`.
@Test func productionCaptureEyeDemoBareFrame() {
    runProductionBatchFixture("production_capture/eye_demo_bare_frame.json")
}

// MARK: - OP_LOG.md §9 Phase P7 — transform CONFIRM production route

/// Build a model with the rect_with_id selection established (the production
/// transform tests' shared setup). Mirrors Rust `transform_production_model`.
private func transformProductionModel() -> Model {
    let svg = readFixture("svg/rect_with_id.svg")
    let model = Model(document: svgToDocument(svg))
    let controller = Controller(model: model)
    model.beginTxn()
    opApply(model, controller, [
        "op": "select_rect", "x": 0.0, "y": 0.0, "width": 96.0, "height": 96.0,
        "extend": false,
    ])
    model.commitTxn()
    return model
}

/// Drive an action's effects through the REAL runEffects with the given resolved
/// `param.*` context, stamping `action` as the txn name. Mirrors Rust
/// `run_transform_action`.
private func runTransformAction(_ model: Model, _ action: String, _ params: [String: Any]) {
    guard let bundle = WorkspaceData.load(),
          let actionDef = bundle.actions()[action] as? [String: Any],
          let effects = actionDef["effects"] as? [Any] else {
        Issue.record("could not load action '\(action)' effects from bundle")
        return
    }
    let store = StateStore()
    let platformEffects = buildYamlToolEffects(model: model)
    runEffects(effects, ctx: ["param": params], store: store,
               actions: bundle.actions(),
               platformEffects: platformEffects,
               model: model, actionName: action)
}

/// True iff the element at `path` carries a non-nil transform.
/// Route 4 slice 5: a scale leaves a Transformed wrapper at the path. Twin of
/// Rust `wrapped_at`.
private func wrappedAt(_ model: Model, _ path: ElementPath) -> Bool {
    if case .live(.transformed)? = model.document.tryGetElement(path) { return true }
    return false
}

private func transformedAt(_ model: Model, _ path: ElementPath) -> Bool {
    guard let el = model.document.tryGetElement(path) else { return false }
    return el.transform != nil
}

/// checkpoint_equivalence for a production-confirm model: replaying the whole
/// journal from the same setup must serialize byte-identically to the live doc.
private func assertConfirmReplayEquivalent(_ model: Model) {
    let live = documentToTestJson(model.document)
    let replayed = replayJournal(readFixture("svg/rect_with_id.svg"),
                                 model.journal, model.journalHeadValue)
    #expect(replayed == live,
        "checkpoint_equivalence: production confirm journal replay != live document")
}

/// Phase P7 — the PRODUCTION confirm path. Drives the REAL
/// scale/rotate/shear_options_confirm actions from the bundle (journal:true) and
/// asserts exactly ONE transform op is journaled carrying the RESOLVED params
/// (rx/ry = the 72×72-pt selection-bounds center = 36, the factors/angle/flags),
/// the live doc is transformed, and checkpoint_equivalence holds. Mirrors Rust
/// `production_transform_confirm_journals_one_op_with_resolved_params`.
@Test func productionTransformConfirmJournalsOneOp() {
    // (scale) uniform 200%, copy=false. 96×96 px → 72×72 pt ⇒ center (36, 36).
    do {
        let model = transformProductionModel()
        runTransformAction(model, "scale_options_confirm", [
            "uniform": true, "uniform_pct": 200.0,
            "horizontal_pct": 100.0, "vertical_pct": 100.0,
            "scale_strokes": true, "scale_corners": false,
            "preview": false, "copy": false,
        ])
        let txn = model.journal.last!
        #expect(txn.ops.map { $0.op } == ["scale_transform"],
            "confirm journals exactly one scale_transform op (copy=false)")
        let p = txn.ops[0].params
        #expect((p["sx"] as? NSNumber)?.doubleValue == 2.0)
        #expect((p["sy"] as? NSNumber)?.doubleValue == 2.0)
        #expect((p["rx"] as? NSNumber)?.doubleValue == 36.0, "rx = selection-bounds center")
        #expect((p["ry"] as? NSNumber)?.doubleValue == 36.0, "ry = selection-bounds center")
        #expect((p["scale_strokes"] as? NSNumber)?.boolValue == true)
        #expect((p["scale_corners"] as? NSNumber)?.boolValue == false)
        #expect((p["wrap"] as? NSNumber)?.boolValue == true, "route 4 slice 5: the op records that it wraps")
        #expect(txn.ops[0].targets == ["rect-1"], "targets = pre-mutation selection id")
        #expect(wrappedAt(model, [0, 0]), "the rect is wrapped in a Transformed after confirm")
        assertConfirmReplayEquivalent(model)
    }
    // (rotate) 30° around the bounds center.
    do {
        let model = transformProductionModel()
        runTransformAction(model, "rotate_options_confirm",
            ["angle": 30.0, "preview": false, "copy": false])
        let txn = model.journal.last!
        #expect(txn.ops.map { $0.op } == ["rotate_transform"], "one rotate_transform op")
        let p = txn.ops[0].params
        #expect((p["angle"] as? NSNumber)?.doubleValue == 30.0)
        #expect((p["rx"] as? NSNumber)?.doubleValue == 36.0)
        #expect((p["ry"] as? NSNumber)?.doubleValue == 36.0)
        #expect(txn.ops[0].targets == ["rect-1"])
        #expect(transformedAt(model, [0, 0]))
        assertConfirmReplayEquivalent(model)
    }
    // (shear) 20° horizontal around the bounds center.
    do {
        let model = transformProductionModel()
        runTransformAction(model, "shear_options_confirm",
            ["angle": 20.0, "axis": "horizontal", "axis_angle": 0.0,
             "preview": false, "copy": false])
        let txn = model.journal.last!
        #expect(txn.ops.map { $0.op } == ["shear_transform"], "one shear_transform op")
        let p = txn.ops[0].params
        #expect((p["angle"] as? NSNumber)?.doubleValue == 20.0)
        #expect(p["axis"] as? String == "horizontal")
        #expect((p["axis_angle"] as? NSNumber)?.doubleValue == 0.0)
        #expect((p["rx"] as? NSNumber)?.doubleValue == 36.0)
        #expect((p["ry"] as? NSNumber)?.doubleValue == 36.0)
        #expect(txn.ops[0].targets == ["rect-1"])
        #expect(transformedAt(model, [0, 0]))
        assertConfirmReplayEquivalent(model)
    }
}

/// Phase P7 — the copy=true composition. Drives the REAL confirm with copy=true
/// and asserts the transaction journals [copy_selection, scale_transform] (TWO
/// ops), the original is untouched, the copy carries the matrix, and
/// checkpoint_equivalence holds. Mirrors Rust
/// `production_transform_copy_journals_two_ops`.
@Test func productionTransformCopyJournalsTwoOps() {
    let model = transformProductionModel()
    runTransformAction(model, "scale_options_confirm", [
        "uniform": true, "uniform_pct": 200.0,
        "horizontal_pct": 100.0, "vertical_pct": 100.0,
        "scale_strokes": true, "scale_corners": false,
        "preview": false, "copy": true,
    ])
    let txn = model.journal.last!
    #expect(txn.ops.map { $0.op } == ["copy_selection", "scale_transform"],
        "copy=true journals [copy_selection, scale_transform] in ONE transaction")
    #expect(txn.ops[0].targets == ["rect-1"], "copy_selection.targets = pre-mutation source id")
    #expect(!transformedAt(model, [0, 0]) && !wrappedAt(model, [0, 0]), "the original is untouched by a copy-transform")
    #expect(wrappedAt(model, [0, 1]), "the duplicate is wrapped (route 4 slice 5)")
    assertConfirmReplayEquivalent(model)
}

// MARK: - Workspace layout equivalence tests

private func assertWorkspaceFixture(_ name: String, _ json: String) {
    let expected = readFixture("expected/\(name).json").trimmingCharacters(in: .whitespacesAndNewlines)
    if json != expected {
        print("=== EXPECTED (\(name)) ===")
        print(expected)
        print("=== ACTUAL (\(name)) ===")
        print(json)
    }
    #expect(json == expected, "Workspace test '\(name)' failed: canonical JSON mismatch")
}

@Test func testWorkspaceDefaultLayout() {
    let layout = WorkspaceLayout.defaultLayout()
    let json = workspaceToTestJson(layout)
    assertWorkspaceFixture("workspace_default", json)
}

@Test func testWorkspaceDefaultWithPanes() {
    var layout = WorkspaceLayout.defaultLayout()
    layout.ensurePaneLayout(viewportW: 1200, viewportH: 800)
    let json = workspaceToTestJson(layout)
    assertWorkspaceFixture("workspace_default_with_panes", json)
}

@Test func testWorkspaceJsonRoundtrip() {
    for name in ["workspace_default", "workspace_default_with_panes"] {
        let fixture = readFixture("expected/\(name).json").trimmingCharacters(in: .whitespacesAndNewlines)
        let parsed = testJsonToWorkspace(fixture)
        let reserialized = workspaceToTestJson(parsed)
        #expect(fixture == reserialized, "Workspace JSON roundtrip failed for '\(name)'")
    }
}

@Test func testStateDefaults() {
    let json = stateDefaultsJson()
    assertWorkspaceFixture("state_defaults", json)
}

@Test func testShortcutStructure() {
    let json = shortcutStructureJson()
    assertWorkspaceFixture("shortcut_structure", json)
}

// MARK: - Workspace operation equivalence tests

/// Harness shim over the RUNTIME layout-op dispatcher (OP_LOG.md §12, Fork 5,
/// Increment 3d-2). The per-verb mutation bodies — once duplicated here — now
/// live in `layoutApply` (Sources/Workspace/LayoutApply.swift), which is the
/// SAME dispatcher the production layout-mutation sites route through. The
/// `workspace_operations/*.json` corpus replays through this shim, so harness
/// and production exercise ONE dispatcher (the layout analogue of how the
/// document corpus replays through op-apply). Kept as a thin wrapper so the
/// existing `runWorkspaceOperationFixture` call site reads unchanged.
private func applyWorkspaceOp(_ layout: inout WorkspaceLayout, _ op: [String: Any]) {
    layoutApply(&layout, op)
}

private func runWorkspaceOperationFixture(_ fixture: String) throws {
    let json = readFixture("workspace_operations/\(fixture)")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    for tc in tests {
        let name = tc["name"] as! String
        let setupName = tc["setup"] as! String
        let expectedFile = tc["expected_json"] as! String
        let ops = tc["ops"] as! [[String: Any]]

        let setupJson = readFixture("expected/\(setupName)").trimmingCharacters(in: .whitespacesAndNewlines)
        var layout = testJsonToWorkspace(setupJson)

        for op in ops {
            applyWorkspaceOp(&layout, op)
        }

        let actual = workspaceToTestJson(layout)
        let expected = readFixture("workspace_operations/\(expectedFile)").trimmingCharacters(in: .whitespacesAndNewlines)

        if actual != expected {
            print("=== EXPECTED (\(name)) ===")
            print(expected)
            print("=== ACTUAL (\(name)) ===")
            print(actual)
        }
        #expect(actual == expected, "Workspace operation test '\(name)' failed")
    }
}

@Test func testWorkspacePanelOps() throws {
    try runWorkspaceOperationFixture("panel_ops.json")
}

@Test func testWorkspacePaneOps() throws {
    try runWorkspaceOperationFixture("pane_ops.json")
}

/// The edge-dock law over an APP's own canvas cell (WORKSPACE.md "Where each
/// edge dock is drawn", jas 823): each row builds a layout, passes a cell and
/// pins the three rectangles. Rust replays the same rows through
/// `edge_rects_reply`, the body of `jas_layout_edge_rects`. One row's cell
/// differs from the held pane layout, so an answer cut from the held layout
/// instead of the cell fails.
@Test func testWorkspaceEdgeDockRects() throws {
    let json = readFixture("workspace_operations/edge_dock_rects.json")
    let tests = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [[String: Any]]
    func rect(_ v: Any?) -> EdgeRect? {
        guard let d = v as? [String: Any] else { return nil }
        return EdgeRect(x: corpusNumber(d["x"])!, y: corpusNumber(d["y"])!,
                        w: corpusNumber(d["w"])!, h: corpusNumber(d["h"])!)
    }
    var rows = 0
    for tc in tests {
        let name = tc["name"] as! String
        let setupJson = readFixture("expected/\(tc["setup"] as! String)").trimmingCharacters(in: .whitespacesAndNewlines)
        var layout = testJsonToWorkspace(setupJson)
        for op in tc["ops"] as! [[String: Any]] {
            let before = workspaceToTestJson(layout)
            applyWorkspaceOp(&layout, op)
            #expect(workspaceToTestJson(layout) != before, "\(name): \(op["op"] ?? "?") changed nothing")
        }
        let cell = tc["cell"] as! [String: Any]
        let got = layout.edgeDockRects(inCell: rect(cell)!,
                                       viewportW: corpusNumber(cell["viewport_w"])!,
                                       viewportH: corpusNumber(cell["viewport_h"])!)
        let expected = tc["expected"] as! [String: Any]
        #expect(got.left == rect(expected["left"]), "\(name): left")
        #expect(got.bottom == rect(expected["bottom"]), "\(name): bottom")
        #expect(got.canvas == rect(expected["canvas"]), "\(name): canvas")
        rows += 1
    }
    #expect(rows >= 4, "the edge-dock corpus replayed only \(rows) rows")
}

// MARK: - 3d-2 production-route tests (OP_LOG.md §12, Fork 5, Option B)
//
// These pin that the PRODUCTION layout-mutation sites route through the SAME
// runtime `layoutApply` dispatcher the harness corpus replays through, and
// that the dispatcher never crashes on malformed input.

/// Production-route pin: drive a real production layout path — the Layers panel
/// hamburger-menu `close_panel` command (`LayersPanel.dispatch`), the same
/// handler the live UI invokes — against a real `WorkspaceLayout`, and assert
/// (1) it produces the SAME layout (`workspaceToTestJson`) as feeding the
/// equivalent op straight to the runtime `layoutApply` dispatcher, proving the
/// production site routes through the one dispatcher; and (2) the dirty signal
/// still fired — `needsSave()` flips true, which is the `bump()` the save path
/// reads to persist. ZERO behavior change vs the pre-3d-2 direct
/// `layout.closePanel(addr)` call.
@Test func testLayoutProductionRouteClosePanel() {
    // A real default layout, marked clean so a post-dispatch `needsSave()`
    // proves the production handler's `bump()` (inside `closePanel`) fired.
    var layout = WorkspaceLayout.defaultLayout()
    layout.markSaved()
    #expect(!layout.needsSave(), "precondition: layout must start clean")

    // The Layers panel address in the default layout (dock 0, group 4, panel 1).
    func findLayers(_ l: WorkspaceLayout) -> PanelAddr? {
        for (_, dock) in l.anchored {
            for (gi, group) in dock.groups.enumerated() {
                if let pi = group.panels.firstIndex(of: .layers) {
                    return PanelAddr(group: GroupAddr(dockId: dock.id, groupIdx: gi), panelIdx: pi)
                }
            }
        }
        return nil
    }
    guard let addr = findLayers(layout) else {
        Issue.record("Layers panel must exist in the default layout")
        return
    }

    // Oracle: the same op fed straight to the runtime dispatcher.
    var oracle = WorkspaceLayout.defaultLayout()
    layoutApply(&oracle, opClosePanel(addr))
    let expected = workspaceToTestJson(oracle)

    // Production path: the Layers panel hamburger-menu dispatcher.
    LayersPanel.dispatch("close_panel", addr: addr, layout: &layout)

    let actual = workspaceToTestJson(layout)
    #expect(actual == expected,
        "production close_panel path diverged from the runtime layoutApply dispatcher")
    #expect(layout.needsSave(),
        "production close_panel must still bump the dirty signal (needsSave)")
}

/// No-panic pin: the runtime `layoutApply` dispatcher MUST tolerate malformed /
/// garbage ops without crashing — production input is never trusted. Missing
/// `op`, unknown verb, wrong-typed params, and missing required `kind` must all
/// SKIP. A well-formed op on a fresh layout must still mutate (sanity),
/// confirming the dispatcher ISN'T inert.
@Test func testLayoutApplyNoPanicOnMalformed() {
    var layout = WorkspaceLayout.defaultLayout()
    layout.ensurePaneLayout(viewportW: 1200, viewportH: 800)

    // None of these must crash; each is a no-op (skip).
    let malformed: [[String: Any]] = [
        [:],                                                       // no "op"
        ["op": 42],                                                // "op" not a string
        ["op": "totally_unknown_verb"],                           // unknown verb
        ["op": "show_panel"],                                     // missing required "kind"
        ["op": "show_panel", "kind": 7],                         // "kind" wrong type
        ["op": "hide_pane"],                                      // missing required "kind"
        ["op": "close_panel"],                                    // missing dock/group/panel
        ["op": "set_pane_position", "pane_id": "x"],             // garbage param
        ["op": "toggle_group_collapsed", "dock_id": -1],        // bad number
        ["op": "redock", "dock_id": "nope"],                    // garbage param
    ]
    for op in malformed {
        layoutApply(&layout, op) // must not crash
    }

    // A WELL-FORMED op must still mutate a fresh layout (dispatcher is live).
    var fresh = WorkspaceLayout.defaultLayout()
    let before = workspaceToTestJson(fresh)
    layoutApply(&fresh, ["op": "toggle_group_collapsed", "dock_id": 0, "group_idx": 0])
    let after = workspaceToTestJson(fresh)
    #expect(before != after, "a well-formed op must still mutate — dispatcher is live")
}

// MARK: - Pane geometry algorithm test vectors

private func parseEdgeSideOp(_ s: String) -> EdgeSide {
    switch s {
    case "right": return .right
    case "top": return .top
    case "bottom": return .bottom
    default: return .left
    }
}

@Test func testAlgorithmPaneGeometry() throws {
    let json = readFixture("algorithms/pane_geometry.json")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    for tc in tests {
        let name = tc["name"] as! String
        let function = tc["function"] as! String
        let args = tc["args"] as! [String: Any]
        let expected = corpusNumber(tc["expected"])!

        let actual: Double
        switch function {
        case "pane_edge_coord":
            let pane = Pane(
                id: PaneId(0),
                kind: .canvas,
                config: .forKind(.canvas),
                x: corpusNumber(args["x"])!,
                y: corpusNumber(args["y"])!,
                width: corpusNumber(args["width"])!,
                height: corpusNumber(args["height"])!
            )
            let edge = parseEdgeSideOp(args["edge"] as! String)
            actual = PaneLayout.paneEdgeCoord(pane, edge)
        default:
            Issue.record("Unknown function: \(function)")
            continue
        }
        #expect(abs(actual - expected) < 0.0001,
            "Pane geometry '\(name)' failed: expected \(expected), got \(actual)")
    }
}

// MARK: - Panel widget-layout (Path B) algorithm vectors

/// Layout PANES (the toolbar) through the same pass, from their own golden:
/// `pane_layout.json` (PATH_B_DESIGN B.7; the toolbar's tool grid is a 2-D
/// grid). A pane is the layout child with that `id` and a `content`.
@Test func testAlgorithmPaneLayout() throws {
    let json = readFixture("algorithms/pane_layout.json")
    let tests = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [[String: Any]]
    #expect(!tests.isEmpty, "pane_layout.json has no vectors")
    let bundlePath = ((fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json") as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: bundlePath) else {
        Issue.record("Failed to read workspace bundle: \(bundlePath)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let panes = ((bundle["layout"] as? [String: Any])?["children"] as? [[String: Any]]) ?? []
    for tc in tests {
        let name = tc["name"] as! String
        #expect(tc["function"] as? String == "layout_panel", "\(name)")
        let args = tc["args"] as! [String: Any]
        let paneId = args["pane"] as! String
        guard let pane = panes.first(where: { ($0["id"] as? String) == paneId && $0["content"] != nil }) else {
            Issue.record("no layout pane '\(paneId)' with content")
            continue
        }
        let availW = corpusInt(args["avail_w"])!
        let availH = corpusInt(args["avail_h"]) ?? 0
        let ctx = (args["ctx"] as? [String: Any]) ?? [:]
        let actual = PanelLayout.layoutPanel(pane, availW: availW, availH: availH, ctx: ctx)
        let actualBytes = try JSONSerialization.data(withJSONObject: actual, options: [.sortedKeys])
        let expectedBytes = try JSONSerialization.data(withJSONObject: tc["expected"]!, options: [.sortedKeys])
        #expect(actualBytes == expectedBytes,
                "Pane layout '\(name)' mismatch:\n  expected: \(String(data: expectedBytes, encoding: .utf8)!)\n  actual:   \(String(data: actualBytes, encoding: .utf8)!)")
    }
}

/// Layout DIALOGS through the same pass, from their own golden:
/// `dialog_layout.json` (STATUS-flask 705; #806's review). A case names a
/// dialog, whose `content` is planned at the dialog's declared width, the width
/// every shell plans it at.
@Test func testAlgorithmDialogLayout() throws {
    let json = readFixture("algorithms/dialog_layout.json")
    let tests = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [[String: Any]]
    #expect(!tests.isEmpty, "dialog_layout.json has no vectors")
    let bundlePath = ((fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json") as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: bundlePath) else {
        Issue.record("Failed to read workspace bundle: \(bundlePath)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let dialogs = (bundle["dialogs"] as? [String: Any]) ?? [:]
    for tc in tests {
        let name = tc["name"] as! String
        #expect(tc["function"] as? String == "layout_panel", "\(name)")
        let args = tc["args"] as! [String: Any]
        let dialogId = args["dialog"] as! String
        guard let dialog = dialogs[dialogId] as? [String: Any],
              let content = dialog["content"] as? [String: Any] else {
            Issue.record("no dialog '\(dialogId)' with content")
            continue
        }
        let availW = corpusInt(args["avail_w"])!
        let availH = corpusInt(args["avail_h"]) ?? 0
        let ctx = (args["ctx"] as? [String: Any]) ?? [:]
        let actual = PanelLayout.layoutPanel(["content": content], availW: availW, availH: availH, ctx: ctx)
        let actualBytes = try JSONSerialization.data(withJSONObject: actual, options: [.sortedKeys])
        let expectedBytes = try JSONSerialization.data(withJSONObject: tc["expected"]!, options: [.sortedKeys])
        #expect(actualBytes == expectedBytes,
                "Dialog layout '\(name)' mismatch:\n  expected: \(String(data: expectedBytes, encoding: .utf8)!)\n  actual:   \(String(data: actualBytes, encoding: .utf8)!)")
    }
}

@Test func testAlgorithmPanelLayout() throws {
    let json = readFixture("algorithms/panel_layout.json")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    // Source of truth is the compiled bundle (workspace/workspace.json), which
    // sits beside test_fixtures at the repo root. Mirror the pane test's
    // fixture-dir resolution.
    let bundlePath = (fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json")
    let standardized = (bundlePath as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: standardized) else {
        Issue.record("Failed to read workspace bundle: \(standardized)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let panels = bundle["panels"] as! [String: Any]

    for tc in tests {
        let name = tc["name"] as! String
        let function = tc["function"] as! String
        #expect(function == "layout_panel", "Unknown function: \(function)")
        let args = tc["args"] as! [String: Any]
        let panelId = args["panel"] as! String
        let availW = corpusInt(args["avail_w"])!
        let availH = corpusInt(args["avail_h"]) ?? 0
        let ctx = (args["ctx"] as? [String: Any]) ?? [:]
        let expected = tc["expected"] as! [[String: Any]]

        let panel = panels[panelId] as! [String: Any]
        let actual = PanelLayout.layoutPanel(panel, availW: availW, availH: availH, ctx: ctx)

        // Compare STRUCTURALLY: canonicalize both sides via JSONSerialization
        // with sorted keys and compare bytes. All values are integers.
        let actualBytes = try JSONSerialization.data(
            withJSONObject: actual, options: [.sortedKeys])
        let expectedBytes = try JSONSerialization.data(
            withJSONObject: expected, options: [.sortedKeys])
        let expStr = String(data: expectedBytes, encoding: .utf8)!
        let actStr = String(data: actualBytes, encoding: .utf8)!
        #expect(actualBytes == expectedBytes,
            "Panel layout '\(name)' mismatch:\nexpected: \(expStr)\nactual:   \(actStr)")
    }
}

// MARK: - Panel widget-TREE (Path B structural snapshot) algorithm vectors

/// The INITIAL STATE MAP the app starts from (no document, no override): the
/// panel-render `state.*` scope ``buildLiveStateMap`` builds, against the
/// reference's spec defaults over EVERY `state:` variable
/// (`initial_state_map.json`). Names every variable that differs.
@Test func testAlgorithmInitialStateMap() throws {
    let json = readFixture("algorithms/initial_state_map.json")
    let tests = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [[String: Any]]
    let expected = tests[0]["expected"] as! [String: Any]
    #expect(expected.count > 100, "the golden carries every state variable: \(expected.count)")
    guard let ws = WorkspaceData.load() else {
        Issue.record("no workspace bundle")
        return
    }
    let live = buildLiveStateMap(ws: ws, model: nil)
    func canon(_ v: Any?) -> String {
        guard let v = v else { return "ABSENT" }
        if v is NSNull { return "null" }
        if let d = try? JSONSerialization.data(withJSONObject: [v], options: [.sortedKeys]) {
            return String(data: d, encoding: .utf8) ?? "?"
        }
        return "\(v)"
    }
    var diffs: [String] = []
    for k in expected.keys.sorted() where canon(live[k]) != canon(expected[k]) {
        diffs.append("\(k): spec \(canon(expected[k])) vs app \(canon(live[k]))")
    }
    #expect(diffs.isEmpty, "\(diffs.count) of \(expected.count) differ:\n\(diffs.joined(separator: "\n"))")
}

/// Every DIALOG through the same widget-tree pass, from its own golden
/// (`dialog_widget_tree.json`, generated from the bundle's whole dialog set).
@Test func testAlgorithmDialogWidgetTree() throws {
    let json = readFixture("algorithms/dialog_widget_tree.json")
    let tests = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [[String: Any]]
    let bundlePath = ((fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json") as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: bundlePath) else {
        Issue.record("Failed to read workspace bundle: \(bundlePath)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let dialogs = (bundle["dialogs"] as? [String: Any]) ?? [:]
    #expect(tests.count == dialogs.count, "one vector per dialog in the bundle")
    var failed: [String] = []
    for tc in tests {
        let name = tc["name"] as! String
        let args = tc["args"] as! [String: Any]
        guard let dialog = dialogs[args["dialog"] as! String] as? [String: Any] else {
            failed.append("\(name) (not in the bundle)")
            continue
        }
        let ctx = (args["ctx"] as? [String: Any]) ?? [:]
        let actual = try JSONSerialization.data(
            withJSONObject: WidgetTree.widgetTree(dialog, ctx: ctx), options: [.sortedKeys])
        let expected = try JSONSerialization.data(withJSONObject: tc["expected"]!, options: [.sortedKeys])
        if actual != expected { failed.append(name) }
    }
    #expect(failed.isEmpty, "dialog widget trees mismatch: \(failed)")
}

@Test func testAlgorithmWidgetTree() throws {
    let json = readFixture("algorithms/panel_widget_tree.json")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    // Source of truth is the compiled bundle (workspace/workspace.json), which
    // sits beside test_fixtures at the repo root. Mirror the panel-layout gate.
    let bundlePath = (fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json")
    let standardized = (bundlePath as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: standardized) else {
        Issue.record("Failed to read workspace bundle: \(standardized)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let panels = bundle["panels"] as! [String: Any]

    for tc in tests {
        let name = tc["name"] as! String
        let function = tc["function"] as! String
        #expect(function == "widget_tree", "Unknown function: \(function)")
        let args = tc["args"] as! [String: Any]
        let panelId = args["panel"] as! String
        let ctx = (args["ctx"] as? [String: Any]) ?? [:]
        let expected = tc["expected"] as! [[String: Any]]

        let panel = panels[panelId] as! [String: Any]
        let actual = WidgetTree.widgetTree(panel, ctx: ctx)

        // Compare STRUCTURALLY: canonicalize both sides via JSONSerialization
        // with sorted keys and compare bytes.
        let actualBytes = try JSONSerialization.data(
            withJSONObject: actual, options: [.sortedKeys])
        let expectedBytes = try JSONSerialization.data(
            withJSONObject: expected, options: [.sortedKeys])
        let expStr = String(data: expectedBytes, encoding: .utf8)!
        let actStr = String(data: actualBytes, encoding: .utf8)!
        #expect(actualBytes == expectedBytes,
            "Widget tree '\(name)' mismatch:\nexpected: \(expStr)\nactual:   \(actStr)")
    }
}

// MARK: - Dropdown action item in force (WIDGET_EVENTS.md, "Showing an item's check")

@Test func testAlgorithmDropdownActionInForce() throws {
    let json = readFixture("algorithms/dropdown_action_in_force.json")
    let doc = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [String: Any]
    let bundlePath = ((fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json") as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: bundlePath) else {
        Issue.record("Failed to read workspace bundle: \(bundlePath)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let vectors = doc["vectors"] as! [[String: Any]]
    var seen = Set<String>()
    for tc in vectors {
        let name = tc["name"] as! String
        let source = tc["actions"] as! String
        let actions: [String: Any]
        switch source {
        case "fixture": actions = doc["actions"] as! [String: Any]
        case "workspace": actions = bundle["actions"] as! [String: Any]
        default: Issue.record("\(name): unknown actions source \(source)"); continue
        }
        let got = WidgetEvent.itemInForce(
            item: tc["item"] as! [String: Any], panelId: tc["panel_id"] as! String,
            actions: actions, scope: tc["scope"] as! [String: Any])
        let expected: Bool? = tc["expected"] is NSNull ? nil : (tc["expected"] as! Bool)
        #expect(got == expected, "dropdown action in force '\(name)': got \(String(describing: got))")
        seen.insert(String(describing: got))
    }
    // Every one of the three answers is exercised, or an arm is vacuous.
    #expect(seen.count == 3, "answers exercised: \(seen)")
}

// MARK: - Panel bind-VALUE (resolved snapshot) algorithm vectors

@Test func testAlgorithmBindValues() throws {
    let json = readFixture("algorithms/panel_bind_values.json")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    // Source of truth is the compiled bundle (workspace/workspace.json), which
    // sits beside test_fixtures at the repo root. Mirror the widget-tree gate.
    let bundlePath = (fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json")
    let standardized = (bundlePath as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: standardized) else {
        Issue.record("Failed to read workspace bundle: \(standardized)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let panels = bundle["panels"] as! [String: Any]

    for tc in tests {
        let name = tc["name"] as! String
        let function = tc["function"] as! String
        #expect(function == "bind_values", "Unknown function: \(function)")
        let args = tc["args"] as! [String: Any]
        let ctx = (args["ctx"] as? [String: Any]) ?? [:]
        let expected = tc["expected"] as! [[String: Any]]

        // A case names a compiled panel (`panel`) or a dialog (`dialog`).
        let subject: [String: Any]
        if let dialogId = args["dialog"] as? String {
            let dialogs = bundle["dialogs"] as! [String: Any]
            subject = dialogs[dialogId] as! [String: Any]
        } else {
            subject = panels[args["panel"] as! String] as! [String: Any]
        }
        let actual = BindValues.bindValues(subject, ctx: ctx)

        // Compare STRUCTURALLY: canonicalize both sides via JSONSerialization
        // with sorted keys and compare bytes. Every field is a string or an
        // int array, so there is no float formatting in the comparison.
        let actualBytes = try JSONSerialization.data(
            withJSONObject: actual, options: [.sortedKeys])
        let expectedBytes = try JSONSerialization.data(
            withJSONObject: expected, options: [.sortedKeys])
        let expStr = String(data: expectedBytes, encoding: .utf8)!
        let actStr = String(data: actualBytes, encoding: .utf8)!
        #expect(actualBytes == expectedBytes,
            "Bind values '\(name)' mismatch:\nexpected: \(expStr)\nactual:   \(actStr)")
    }
}

/// The census 5.8 claim, in this port: two data scopes differing only in
/// `panel.hex` — "664040" vs "664141", the colour divergence's byte pattern —
/// are INDISTINGUISHABLE to `widgetTree` (key names only) and to `layoutPanel`
/// (scalar count times a constant), and differ in exactly one `bindValues` row.
/// That difference is the reason this family exists, so it is asserted here
/// rather than only in the shared corpus.
@Test func bindValuesSeparatesEqualLengthHexWhereTheOlderGatesCannot() throws {
    let bundlePath = (fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json")
    let standardized = (bundlePath as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: standardized) else {
        Issue.record("Failed to read workspace bundle: \(standardized)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let panels = bundle["panels"] as! [String: Any]
    let panel = panels["color_panel_content"] as! [String: Any]

    func ctxOf(_ hex: String) -> [String: Any] {
        ["state": ["fill_color": "#664040", "fill_on_top": true],
         "panel": ["mode": "hsb", "hex": hex]]
    }
    func bytes(_ o: Any) throws -> Data {
        try JSONSerialization.data(withJSONObject: o, options: [.sortedKeys])
    }
    let a = ctxOf("664040")
    let b = ctxOf("664141")

    #expect(try bytes(WidgetTree.widgetTree(panel, ctx: a))
            == bytes(WidgetTree.widgetTree(panel, ctx: b)),
            "widgetTree is expected to be blind to bind VALUES")
    #expect(try bytes(PanelLayout.layoutPanel(panel, availW: 228, availH: 600, ctx: a))
            == bytes(PanelLayout.layoutPanel(panel, availW: 228, availH: 600, ctx: b)),
            "layoutPanel is expected to be blind to equal-length text")

    let rowsA = BindValues.bindValues(panel, ctx: a)
    let rowsB = BindValues.bindValues(panel, ctx: b)
    #expect(rowsA.count == rowsB.count)
    var diff: [([String: Any], [String: Any])] = []
    for (x, y) in zip(rowsA, rowsB) {
        if try bytes(x) != bytes(y) { diff.append((x, y)) }
    }
    #expect(diff.count == 1, "expected exactly one differing row, got \(diff.count)")
    if let (x, y) = diff.first {
        #expect(x["id"] as? String == "cp_hex")
        #expect(x["key"] as? String == "bind.value")
        #expect(x["value"] as? String == "664040")
        #expect(y["value"] as? String == "664141")
    }
}

// MARK: - Panel on-screen (the derivation menu_state takes as GIVEN)

/// menu_state.json feeds the `panels` map in as INPUT, so nothing watched how
/// that map is computed from a dock layout — the seam where a panel can be a
/// group MEMBER while being off screen (a background tab, a collapsed
/// group/dock, a hidden dock pane). These vectors pin the predicate itself.
@Test func testAlgorithmPanelOnScreen() throws {
    let json = readFixture("algorithms/panel_on_screen.json")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    let all16: [(String, PanelKind)] = [
        ("layers", .layers), ("color", .color), ("swatches", .swatches),
        ("brushes", .brushes), ("gradient", .gradient), ("stroke", .stroke),
        ("properties", .properties), ("character", .character),
        ("paragraph", .paragraph), ("artboards", .artboards), ("align", .align),
        ("boolean", .boolean), ("opacity", .opacity), ("magic_wand", .magicWand),
        ("symbols", .symbols), ("concepts", .concepts),
    ]

    #expect(!tests.isEmpty, "panel_on_screen corpus is empty")
    for tc in tests {
        let name = tc["name"] as! String
        let function = tc["function"] as! String
        #expect(function == "panel_on_screen", "Unknown function: \(function)")
        let args = tc["args"] as! [String: Any]
        let layoutJson = try JSONSerialization.data(withJSONObject: args["layout"]!)
        let layout = testJsonToWorkspace(String(data: layoutJson, encoding: .utf8)!)
        let expected = tc["expected"] as! [String: Bool]
        #expect(expected.count == all16.count, "'\(name)' must name every kind")
        for (id, kind) in all16 {
            let want = expected[id]!
            #expect(
                layout.panelOnScreen(kind) == want,
                "'\(name)': panelOnScreen(\(id)) should be \(want)")
        }
    }
}

/// Laying a user's saved libraries over the bundle's at launch: the Mac's
/// own loader (`BrushLibraryStore.load` / `loadSwatches` / `loadGradients`)
/// and `merged`, over the same file as Rust's
/// `algorithm_user_library_merge_vectors`, which the engine's Windows door
/// (`jas_engine_load_user_libraries`) runs. Expected values come from the RULE.
@Test func testAlgorithmUserLibraryMerge() throws {
    let json = readFixture("algorithms/user_library_merge.json")
    let doc = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [String: Any]
    let bundle = doc["bundle"] as! [String: Any]
    let cases = doc["cases"] as! [[String: Any]]
    let kinds = ["brush_libraries", "swatch_libraries", "gradient_libraries"]
    let base = FileManager.default.temporaryDirectory
        .appendingPathComponent("jas-user-libs-\(ProcessInfo.processInfo.processIdentifier)")
    defer { try? FileManager.default.removeItem(at: base) }
    var failures: [String] = []
    var kept = 0
    for (i, c) in cases.enumerated() {
        let name = c["name"] as! String
        let root = base.appendingPathComponent(String(format: "%02d", i))
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        for (rel, text) in c["files"] as! [String: String] {
            let url = root.appendingPathComponent(rel)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: url, atomically: true, encoding: .utf8)
        }
        let store = BrushLibraryStore(root: root)
        let user: [String: [String: Any]] = [
            "brush_libraries": store.load(),
            "swatch_libraries": store.loadSwatches(),
            "gradient_libraries": store.loadGradients(),
        ]
        let expected = c["expected"] as! [String: Any]
        var same = true
        for kind in kinds {
            let got = BrushLibraryStore.merged(bundle: bundle[kind] as! [String: Any], user: user[kind]!)
            let want = expected[kind] as! [String: Any]
            if !NSDictionary(dictionary: got).isEqual(to: want) {
                failures.append("\(name) [\(kind)]: got \(got), want \(want)")
            }
            if !NSDictionary(dictionary: want).isEqual(to: bundle[kind] as! [String: Any]) { same = false }
        }
        if same { kept += 1 }
    }
    #expect(kept >= 3 && cases.count - kept >= 3, "\(kept) of \(cases.count) cases keep the bundle")
    #expect(failures.isEmpty, "\(failures.count) wrong:\n\(failures.joined(separator: "\n"))")
}

/// A tile's selection outline (`bind.selected_in`), scoped by its `select`'s
/// library. The same file as Rust's `algorithm_tile_selected_in_vectors`;
/// the expected values come from the RULE (the corpus's generator).
@Test func testAlgorithmTileSelectedIn() throws {
    let json = readFixture("algorithms/tile_selected_in.json")
    let doc = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [String: Any]
    let cases = doc["cases"] as! [[String: Any]]
    let trues = cases.filter { $0["expected"] as! Bool }.count
    #expect(trues >= 3 && cases.count - trues >= 3, "\(trues) true of \(cases.count)")
    #expect(cases.contains { $0["name"] as! String == "swatch_same_index_in_another_library_is_not_selected" })
    var failures: [String] = []
    for c in cases {
        let name = c["name"] as! String
        let want = c["expected"] as! Bool
        let got = widgetSelectedIn(c["element"] as! [String: Any], context: c["context"] as! [String: Any])
        if got != want { failures.append("\(name): got \(got), want \(want)") }
    }
    #expect(failures.isEmpty, "\(failures.count) of \(cases.count) cases wrong:\n\(failures.joined(separator: "\n"))")
}

/// When a colour swatch is a button and when Tab stops on it (row 752). The
/// same file as Rust's `algorithm_swatch_press_vectors`.
@Test func testAlgorithmSwatchPress() throws {
    let json = readFixture("algorithms/swatch_press.json")
    let doc = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!) as! [String: Any]
    let cases = doc["cases"] as! [[String: Any]]
    #expect(cases.count >= 10)
    for c in cases {
        let node = c["node"] as! [String: Any]
        #expect(swatchIsButton(node) == (c["button"] as! Bool), "\(c["name"]!): button")
        #expect(swatchIsStop(node, context: c["scope"] as! [String: Any]) == (c["stop"] as! Bool), "\(c["name"]!): stop")
    }
}

// MARK: - The two dynamic submenus (menu_workspace, menu_appearance)

/// The entries each dynamic submenu lists, which menu_state.json cannot see.
/// Generated from the reference by scripts/gen_submenu_entries_corpus.py.
@Test func testAlgorithmSubmenuEntries() throws {
    let data = readFixture("algorithms/submenu_entries.json").data(using: .utf8)!
    let cases = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]
    #expect(cases.count >= 9, "the corpus has \(cases.count) cases")
    for tc in cases {
        let name = tc["name"] as! String
        let args = tc["args"] as! [String: Any]
        let actual: [MenuState.SubmenuEntry]
        switch tc["function"] as! String {
        case "workspace_entries":
            actual = MenuState.workspaceEntries(saved: args["saved"] as! [String], active: args["active"] as! String)
        case "appearance_entries":
            let apps = (args["appearances"] as! [[String: Any]]).map { ($0["name"] as! String, $0["label"] as! String) }
            actual = MenuState.appearanceEntries(apps, active: args["active"] as? String)
        case let other:
            Issue.record("Unknown function: \(other)"); continue
        }
        let expected = (tc["expected"] as! [[String: Any]]).map {
            MenuState.SubmenuEntry(name: $0["name"] as! String, label: $0["label"] as! String,
                                   checked: $0["checked"] as! Bool)
        }
        #expect(actual == expected, "submenu entries '\(name)' mismatch")
    }
}

// MARK: - Menu enabled/checked state (chrome seam) algorithm vectors

@Test func testAlgorithmMenuState() throws {
    let json = readFixture("algorithms/menu_state.json")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    // Source of truth is the compiled bundle (workspace/workspace.json), which
    // sits beside test_fixtures at the repo root. Mirror the widget-tree gate.
    let bundlePath = (fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json")
    let standardized = (bundlePath as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: standardized) else {
        Issue.record("Failed to read workspace bundle: \(standardized)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let menubar = bundle["menubar"] as! [Any]

    for tc in tests {
        let name = tc["name"] as! String
        let function = tc["function"] as! String
        #expect(function == "menu_state", "Unknown function: \(function)")
        let args = tc["args"] as! [String: Any]
        let ctx = (args["ctx"] as? [String: Any]) ?? [:]
        let expected = tc["expected"] as! [[String: Any]]

        let actual = MenuState.menuState(menubar, ctx)

        // Compare STRUCTURALLY: canonicalize both sides via JSONSerialization
        // with sorted keys and compare bytes.
        let actualBytes = try JSONSerialization.data(
            withJSONObject: actual, options: [.sortedKeys])
        let expectedBytes = try JSONSerialization.data(
            withJSONObject: expected, options: [.sortedKeys])
        let expStr = String(data: expectedBytes, encoding: .utf8)!
        let actStr = String(data: actualBytes, encoding: .utf8)!
        #expect(actualBytes == expectedBytes,
            "Menu state '\(name)' mismatch:\nexpected: \(expStr)\nactual:   \(actStr)")
    }
}

// MARK: - Panel-menu enabled/checked state (chrome seam) algorithm vectors

/// The PANEL-menu arm of the same chrome seam.
///
/// `menu_state.json` pins the MENUBAR; nothing pinned a panel hamburger
/// menu's dynamic state, and the gap was not academic. Until this landed
/// jas_dioxus answered every panel-menu `checked_when` with a hard-coded
/// `false` while this port answered five of the Brushes panel's with a
/// hand-coded `arr.contains { ($0 as? String) == v }` — the same predicate,
/// two answers, which is precisely what the prime directive forbids.
///
/// The subject is the SAME `MenuState.menuState` walk, applied to a panel's
/// `menu:` array wrapped as one menu, so paths read `[0, i]`.
@Test func testAlgorithmPanelMenuState() throws {
    let json = readFixture("algorithms/panel_menu_state.json")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    let bundlePath = (fixturesPath() as NSString)
        .appendingPathComponent("../workspace/workspace.json")
    let standardized = (bundlePath as NSString).standardizingPath
    guard let bundleData = FileManager.default.contents(atPath: standardized) else {
        Issue.record("Failed to read workspace bundle: \(standardized)")
        return
    }
    let bundle = try JSONSerialization.jsonObject(with: bundleData) as! [String: Any]
    let panels = bundle["panels"] as! [String: Any]

    #expect(tests.count >= 6, "corpus shrank: \(tests.count) cases")
    var checkedRows = 0
    for tc in tests {
        let name = tc["name"] as! String
        let function = tc["function"] as! String
        #expect(function == "panel_menu_state", "Unknown function: \(function)")
        let args = tc["args"] as! [String: Any]
        let pid = args["panel"] as! String
        let ctx = (args["ctx"] as? [String: Any]) ?? [:]
        let expected = tc["expected"] as! [[String: Any]]
        guard let panel = panels[pid] as? [String: Any],
              let menu = panel["menu"] as? [Any] else {
            Issue.record("panel \(pid) has no menu in the bundle")
            continue
        }

        let actual = MenuState.menuState([["items": menu]], ctx)

        let actualBytes = try JSONSerialization.data(
            withJSONObject: actual, options: [.sortedKeys])
        let expectedBytes = try JSONSerialization.data(
            withJSONObject: expected, options: [.sortedKeys])
        let expStr = String(data: expectedBytes, encoding: .utf8)!
        let actStr = String(data: actualBytes, encoding: .utf8)!
        #expect(actualBytes == expectedBytes,
            "Panel menu state '\(name)' mismatch:\nexpected: \(expStr)\nactual:   \(actStr)")
        checkedRows += expected.filter { $0["checked"] is Bool }.count
    }
    // Anti-vacuity: a runner over rows that carry no predicate passes without
    // evaluating anything.
    #expect(checkedRows >= 29, "only \(checkedRows) checked rows evaluated")
}

// MARK: - Panel-state WRITE round trip (chrome seam) algorithm vectors

/// The panel-state WRITE arm of the same chrome seam.
///
/// `panel_menu_state.json` seeds a panel scope directly and pins how the check
/// marks are DERIVED from it. It says nothing about how that scope comes to
/// hold the user's choices, and that is where the two active ports diverged
/// next: jas_dioxus stored no Brushes panel state at all — its
/// `set_panel_state` handler dispatched on the effect's `key` alone, ignored
/// the `panel:` the effect names and fell through to the STROKE panel — so
/// every Brushes check mark evaluated the declared default forever while this
/// port's shared panel store moved with the user.
///
/// The subject is the round trip: declared defaults, the generic
/// `set_panel_state` effect, the scope read back, the panel's own menu
/// evaluated against it. This port drives it through the SAME `StateStore` the
/// app uses, so it is the oracle here rather than a re-statement.
@Test func testAlgorithmPanelStateWrites() throws {
    let json = readFixture("algorithms/panel_state_writes.json")
    let data = json.data(using: .utf8)!
    let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    guard let ws = WorkspaceData.load() else {
        Issue.record("Failed to load the workspace bundle")
        return
    }
    let panels = ws.data["panels"] as! [String: Any]

    #expect(tests.count >= 8, "corpus shrank: \(tests.count) cases")
    var checkedRows = 0
    var panelsSeen = Set<String>()
    for tc in tests {
        let name = tc["name"] as! String
        let function = tc["function"] as! String
        #expect(function == "panel_state_writes", "Unknown function: \(function)")
        let args = tc["args"] as! [String: Any]
        let pid = args["panel"] as! String
        panelsSeen.insert(pid)
        let writes = args["writes"] as! [[String: Any]]
        #expect(!writes.isEmpty, "case '\(name)' performs no write")
        let expected = tc["expected"] as! [String: Any]

        // This port's storage, driven exactly as an action's effect drives it.
        let store = StateStore()
        store.initPanel(pid, defaults: ws.panelStateDefaults(pid))
        store.setActivePanel(pid)
        // `write_as` is the YAML's SHORT spelling of the panel; the scope is
        // read back by the content id. The store canonicalises at its
        // boundary (`StateStore.panelContentId`) or the case reds.
        let writeAs = (args["write_as"] as? String) ?? pid
        for w in writes {
            runEffects(
                [["set_panel_state": ["panel": writeAs, "key": w["key"]!, "value": w["value"]!]]],
                ctx: [:], store: store)
        }
        let scope = store.getPanelState(pid)

        let scopeBytes = try JSONSerialization.data(
            withJSONObject: scope, options: [.sortedKeys])
        let wantScopeBytes = try JSONSerialization.data(
            withJSONObject: expected["panel_state"] as! [String: Any], options: [.sortedKeys])
        let wantScopeStr = String(data: wantScopeBytes, encoding: .utf8)!
        let scopeStr = String(data: scopeBytes, encoding: .utf8)!
        #expect(scopeBytes == wantScopeBytes,
            "Panel scope after the writes of '\(name)' mismatch:\nexpected: \(wantScopeStr)\nactual:   \(scopeStr)")

        guard let panel = panels[pid] as? [String: Any],
              let menu = panel["menu"] as? [Any] else {
            Issue.record("panel \(pid) has no menu in the bundle")
            continue
        }
        let ctx: [String: Any] = ["panel": scope, "preferences": args["preferences"] ?? [:]]
        let actual = MenuState.menuState([["items": menu]], ctx)
        let expectedMenu = expected["menu"] as! [[String: Any]]
        let actualBytes = try JSONSerialization.data(
            withJSONObject: actual, options: [.sortedKeys])
        let expectedBytes = try JSONSerialization.data(
            withJSONObject: expectedMenu, options: [.sortedKeys])
        let expMenuStr = String(data: expectedBytes, encoding: .utf8)!
        let actMenuStr = String(data: actualBytes, encoding: .utf8)!
        #expect(actualBytes == expectedBytes,
            "Panel menu after '\(name)' mismatch:\nexpected: \(expMenuStr)\nactual:   \(actMenuStr)")
        checkedRows += expectedMenu.filter { $0["checked"] is Bool }.count
    }
    // Anti-vacuity: rows with no predicate pass without evaluating anything,
    // and a corpus naming one panel is satisfied by a Brushes-shaped hook.
    #expect(checkedRows >= 70, "only \(checkedRows) checked rows evaluated")
    #expect(panelsSeen.count >= 2, "only one panel covered")
}

// MARK: - Hit test algorithm vectors

@Test func algorithmHitTestVectors() throws {
    let json = readFixture("algorithms/hit_test.json")
    let data = json.data(using: .utf8)!
    let tests = try JSONDecoder().decode([HitTestCase].self, from: data)

    // Use JSONSerialization for richer type handling (polygon arrays).
    let rawData = json.data(using: .utf8)!
    let rawTests = try JSONSerialization.jsonObject(with: rawData) as! [[String: Any]]

    for tc in rawTests {
        let name = tc["name"] as! String
        let function = tc["function"] as! String
        let args = tc["args"] as! [Double]
        let expected = tc["expected"] as! Bool
        let filled = corpusFlag(tc["filled"])

        let actual: Bool
        switch function {
        case "point_in_rect":
            actual = pointInRect(args[0], args[1], args[2], args[3], args[4], args[5])
        case "segments_intersect":
            actual = segmentsIntersect(args[0], args[1], args[2], args[3], args[4], args[5], args[6], args[7])
        case "segment_intersects_rect":
            actual = segmentIntersectsRect(args[0], args[1], args[2], args[3], args[4], args[5], args[6], args[7])
        case "rects_intersect":
            actual = rectsIntersect(args[0], args[1], args[2], args[3], args[4], args[5], args[6], args[7])
        case "circle_intersects_rect":
            actual = circleIntersectsRect(args[0], args[1], args[2], args[3], args[4], args[5], args[6], filled: filled)
        case "ellipse_intersects_rect":
            actual = ellipseIntersectsRect(args[0], args[1], args[2], args[3], args[4], args[5], args[6], args[7], filled: filled)
        case "point_in_polygon":
            let polyRaw = tc["polygon"] as! [[Double]]
            let poly = polyRaw.map { ($0[0], $0[1]) }
            actual = pointInPolygon(args[0], args[1], poly)
        // Element-level marquee / lasso: `element` is a test-JSON element,
        // `args` the marquee rect x/y/w/h, `polygon` the lasso outline.
        case "element_intersects_rect":
            let elem = parseElement(tc["element"]!)
            actual = elementIntersectsRect(elem, args[0], args[1], args[2], args[3])
        case "element_intersects_polygon":
            let elem = parseElement(tc["element"]!)
            let polyRaw = tc["polygon"] as! [[Double]]
            actual = elementIntersectsPolygon(elem, polyRaw.map { ($0[0], $0[1]) })
        default:
            Issue.record("Unknown function: \(function)")
            continue
        }
        #expect(actual == expected, "Hit test '\(name)' failed: expected \(expected), got \(actual)")
    }
}

/// The identity moves no point, so every null-transform element vector in the
/// shared hit-test corpus must answer the same with an identity transform. An
/// element WITH a transform takes the polygon path, so a kind that either path
/// forgets answers differently the moment it gains one (TRANSFORMHIT,
/// `d464b3b0`). The corpus pins explicit control pairs for some kinds; this is
/// the property over every element vector in it. Mirrors
/// `hit_test_identity_transform_changes_no_answer` in Rust and the reference's
/// `test_identity_transform_changes_no_answer_over_the_shared_corpus`, which
/// found 9 of 31 disagreeing there before its arms were ported.
@Test func hitTestIdentityTransformChangesNoAnswer() throws {
    let json = readFixture("algorithms/hit_test.json")
    let rawTests = try JSONSerialization.jsonObject(with: json.data(using: .utf8)!)
        as! [[String: Any]]
    let identity: [String: Any] = ["a": 1.0, "b": 0.0, "c": 0.0, "d": 1.0, "e": 0.0, "f": 0.0]
    var checked = 0
    for tc in rawTests {
        let function = tc["function"] as! String
        guard function == "element_intersects_rect" || function == "element_intersects_polygon"
        else { continue }
        var moved = tc["element"] as! [String: Any]
        guard moved["transform"] is NSNull else { continue }
        moved["transform"] = identity
        let plain = parseElement(tc["element"]!)
        let ident = parseElement(moved)
        #expect(ident.transform != nil, "\(tc["name"]!): the identity did not reach the element")
        let a: Bool, b: Bool
        if function == "element_intersects_rect" {
            let r = tc["args"] as! [Double]
            a = elementIntersectsRect(plain, r[0], r[1], r[2], r[3])
            b = elementIntersectsRect(ident, r[0], r[1], r[2], r[3])
        } else {
            let poly = (tc["polygon"] as! [[Double]]).map { ($0[0], $0[1]) }
            a = elementIntersectsPolygon(plain, poly)
            b = elementIntersectsPolygon(ident, poly)
        }
        #expect(a == b, "\(tc["name"]!): \(a) with no transform, \(b) with the identity")
        checked += 1
    }
    // A floor, not a pin: an added vector passes, a lost enumeration does not.
    #expect(checked >= 32, "only \(checked) null-transform element vectors reached")
}

// MARK: - number_input commit vectors

/// The `number_input` COMMIT corpus: typed text → the value written to state,
/// or nothing at all. Acceptance goldens are derived from the live reference's
/// numeric-string coercion (see the fixture's `_doc`); the clamp goldens are the
/// widget's declared-bounds rule. Mirror of Rust's
/// `algorithm_number_commit_vectors`; run port-against-port by
/// `scripts/cross_language_algorithms.py --algo number_commit`.
@Test func algorithmNumberCommitVectors() throws {
    let json = readFixture("algorithms/number_commit.json")
    let doc = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! [String: Any]
    let vectors = doc["vectors"] as! [[String: Any]]
    #expect(!vectors.isEmpty, "number_commit.json is empty")

    for tc in vectors {
        let name = tc["name"] as! String
        let text = tc["text"] as! String
        let minVal = corpusNumber(tc["min"])
        let maxVal = corpusNumber(tc["max"])
        let expected = corpusNumber(tc["expected"])
        let got = numberInputCommit(text: text, min: minVal, max: maxVal)
        #expect(got == expected,
                "number_commit '\(name)': text \(text.debugDescription) with min \(String(describing: minVal)) max \(String(describing: maxVal)) gave \(String(describing: got)), corpus pins \(String(describing: expected))")
    }
}

// MARK: - Colour bar vectors

/// The colour bar corpus: a point normalized to [0,1]^2 -> the colour the bar
/// shows there. Goldens derived from the spec's formula
/// (`scripts/derive_color_bar_goldens.py`). Mirror of Rust's
/// `algorithm_color_bar_vectors`; run port-against-port by
/// `scripts/cross_language_algorithms.py --algo color_bar`.
@Test func algorithmColorBarVectors() throws {
    let json = readFixture("algorithms/color_bar.json")
    let doc = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! [String: Any]
    let vectors = doc["vectors"] as! [[String: Any]]
    #expect(vectors.count >= 12, "color_bar.json has \(vectors.count) vectors")
    for tc in vectors {
        let name = tc["name"] as! String
        let u = corpusNumber(tc["u"])!
        let v = corpusNumber(tc["v"])!
        let expected = tc["expected"] as! String
        #expect(colorBarHex(u, v) == expected,
                "color_bar '\(name)': (\(u), \(v)) gave \(colorBarHex(u, v)), corpus pins \(expected)")
    }
}

/// A word and the colour it names: typed in a hex box (`typedHex`), and read by the
/// expression language (`parseHex`). Mirror of Rust's `algorithm_typed_hex_vectors` and
/// the reference's `test_typed_hex.py`.
@Test func algorithmTypedHexVectors() throws {
    let doc = try JSONSerialization.jsonObject(with: Data(readFixture("algorithms/typed_hex.json").utf8)) as! [String: Any]
    let vectors = doc["vectors"] as! [[String: Any]]
    #expect(vectors.count >= 22, "typed_hex.json has \(vectors.count) vectors")
    func spell(_ c: (UInt8, UInt8, UInt8)?) -> String? { c.map { rgbToHex($0.0, $0.1, $0.2) } }
    for v in vectors {
        let text = v["text"] as! String
        let got = [spell(typedHex(text, webSafe: false)), spell(typedHex(text, webSafe: true)), spell(parseHex(text))]
        let want = [v["typed"] as? String, v["web_safe"] as? String, v["parsed"] as? String]
        #expect(got == want, "typed_hex '\(v["name"] as! String)'")
    }
}

/// The Color Picker's two picks (`stripValue`, `gradientSB`): a normalized
/// point -> the value written. Goldens derived from the spec's formula
/// (`scripts/derive_picker_picks_goldens.py`). `expected` within 1e-9;
/// `written` is the pick's `.rounded()`, half away from zero. Mirror of Rust's
/// `algorithm_picker_picks_vectors` and the reference's `test_picker_picks.py`.
@Test func algorithmPickerPicksVectors() throws {
    let json = readFixture("algorithms/picker_picks.json")
    let doc = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! [String: Any]
    let vectors = doc["vectors"] as! [[String: Any]]
    var strips = 0, fields = 0
    for tc in vectors {
        let name = tc["name"] as! String
        let v = corpusNumber(tc["v"])!
        switch tc["function"] as! String {
        case "strip_value":
            strips += 1
            let got = stripValue(v: v, max: corpusNumber(tc["max"])!)
            let want = corpusNumber(tc["expected"])!
            #expect(abs(got - want) < 1e-9, "strip_value '\(name)': \(got), corpus pins \(want)")
            #expect(Int(got.rounded()) == corpusInt(tc["written"])!, "strip_value '\(name)' written")
        case "gradient_sb":
            fields += 1
            let (s, b) = gradientSB(u: corpusNumber(tc["u"])!, v: v)
            let want = (tc["expected"] as! [NSNumber]).map { $0.doubleValue }
            #expect(abs(s - want[0]) < 1e-9 && abs(b - want[1]) < 1e-9,
                    "gradient_sb '\(name)': (\(s), \(b)), corpus pins (\(want[0]), \(want[1]))")
            let written = (tc["written"] as! [NSNumber]).map { $0.intValue }
            #expect([Int(s.rounded()), Int(b.rounded())] == written, "gradient_sb '\(name)' written")
        default:
            Issue.record("picker_picks '\(name)': unknown function")
        }
    }
    #expect(strips >= 8 && fields >= 8, "picker_picks.json has \(strips) strip and \(fields) field vectors")
}

/// The Color Picker's strip and field commits (finding 13, step 2b): every
/// vector of `picker_commits.json` parses to its `value`, or is refused when
/// its refusal is `BadValue`. Swift's dialog view writes its picks natively
/// (`onDialogWrite`), never through `WidgetEvent`, so the parse is what this
/// port is held to (STATUS-flask §697). Mirror of Rust's
/// `the_picker_kinds_parse_replays_picker_commits_json` and the reference's
/// `test_a_picker_commit_replays_picker_commits_json`.
@Test func algorithmPickerCommitsParse() throws {
    let json = readFixture("algorithms/picker_commits.json")
    let doc = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! [String: Any]
    let vectors = doc["vectors"] as! [[String: Any]]
    for tc in vectors {
        let name = tc["name"] as! String
        let widget: [String: Any] = ["type": tc["kind"] as! String]
        let parsed = WidgetEvent.parseCommit(widget: widget, text: tc["text"] as! String)
        if (tc["refusal"] as? String) == "BadValue" {
            #expect(!parsed.accepted, "picker_commits '\(name)': refused")
            continue
        }
        #expect(parsed.accepted, "picker_commits '\(name)': accepted")
        if let want = tc["value"] as? [NSNumber] {
            #expect((parsed.value as? [Double]) == want.map { $0.doubleValue }, "picker_commits '\(name)': the point")
        } else {
            #expect((parsed.value as? Double) == corpusNumber(tc["value"])!, "picker_commits '\(name)': v")
        }
    }
    #expect(vectors.count >= 20, "picker_commits.json has \(vectors.count) vectors")
}

// MARK: - Option rows (SCHEMA.md `options`)

/// The `options` corpus: how a literal list reads, and what a commit of each
/// text accepts. A bare `separator` is a DIVIDER and never a value. Mirror of
/// Rust's `algorithm_option_rows_vectors` and the reference's
/// `test_the_shared_option_rows_corpus`. Before it, this port's views cast
/// `options` to `[[String: Any]]`, which fails WHOLE on any list holding a bare
/// item: the blend-mode menu and every numeric preset list drew EMPTY.
@Test func algorithmOptionRowsVectors() throws {
    let json = readFixture("algorithms/option_rows.json")
    let doc = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! [String: Any]
    let vectors = doc["vectors"] as! [[String: Any]]
    #expect(vectors.count >= 8, "option_rows.json is short: \(vectors.count)")

    var commits = 0
    var dividers = 0
    for tc in vectors {
        let name = tc["name"] as! String
        let want = tc["rows"] as! [[String: Any]]
        let got = WidgetEvent.optionRows(tc["options"])?.map { $0.asJSON() } ?? []
        #expect(got.count == want.count, "option_rows '\(name)': \(got.count) rows, corpus pins \(want.count)")
        for (g, w) in zip(got, want) {
            #expect(NSDictionary(dictionary: g).isEqual(to: w), "option_rows '\(name)': \(g) vs \(w)")
        }
        dividers += want.filter { $0["kind"] as? String == "separator" }.count
        let widget: [String: Any] = ["type": "select", "options": tc["options"]!]
        for c in tc["commits"] as! [[String: Any]] {
            let text = c["text"] as! String
            let accepted = c["accepted"] as! Bool
            let r = WidgetEvent.parseCommit(widget: widget, text: text)
            #expect(r.accepted == accepted, "option_rows '\(name)': commit \(text.debugDescription) accepted=\(r.accepted)")
            if accepted, let v = r.value {
                #expect(WidgetEvent.optionText(v) == WidgetEvent.optionText(c["value"]!),
                        "option_rows '\(name)': commit \(text.debugDescription) gave \(v)")
            }
            commits += 1
        }
    }
    #expect(commits > 10 && dividers >= 3, "vacuous: \(commits) commits, \(dividers) dividers")
    #expect(WidgetEvent.optionRows("state.font_families") == nil, "computed options have no rows")
}

// MARK: - Colour conversion algorithm vectors

/// The colour-conversion corpus: the four primitives every port's Color panel is
/// built out of, goldens derived from the spec formulas rather than captured
/// from a port.
///
/// The `panel_channels` family is the one that matters most. It pins the ORDER
/// the panel's channel derivation applies the conversions in — quantise the
/// float colour to three 8-bit values FIRST, then convert those — which is the
/// contract this port's overlay broke by asking the float colour for its own
/// h/s/b instead (COLORTIERS, 2026-07-26). Mirror of Rust's
/// `algorithm_color_convert_vectors`; run port-against-port by
/// `scripts/cross_language_algorithms.py --algo color_convert`.
@Test func algorithmColorConvertVectors() throws {
    let json = readFixture("algorithms/color_convert.json")
    let doc = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! [String: Any]
    let vectors = doc["vectors"] as! [[String: Any]]
    #expect(!vectors.isEmpty, "color_convert.json is empty")

    for tc in vectors {
        let name = tc["name"] as! String
        switch tc["function"] as! String {
        case "rgb_to_hsb":
            let a = (tc["rgb"] as! [NSNumber]).map { $0.intValue }
            let (h, s, b) = rgbToHsb(UInt8(a[0]), UInt8(a[1]), UInt8(a[2]))
            #expect([h, s, b] == (tc["expected"] as! [NSNumber]).map { $0.intValue },
                    "color_convert '\(name)': rgb_to_hsb gave \([h, s, b])")
        case "hsb_to_rgb":
            let a = (tc["hsb"] as! [NSNumber]).map { $0.doubleValue }
            let (r, g, b) = hsbToRgb(a[0], a[1], a[2])
            #expect([Int(r), Int(g), Int(b)]
                        == (tc["expected"] as! [NSNumber]).map { $0.intValue },
                    "color_convert '\(name)': hsb_to_rgb gave \([r, g, b])")
        case "rgb_to_cmyk":
            let a = (tc["rgb"] as! [NSNumber]).map { $0.intValue }
            let (c, m, y, k) = rgbToCmyk(UInt8(a[0]), UInt8(a[1]), UInt8(a[2]))
            #expect([c, m, y, k] == (tc["expected"] as! [NSNumber]).map { $0.intValue },
                    "color_convert '\(name)': rgb_to_cmyk gave \([c, m, y, k])")
        case "panel_channels":
            let a = (tc["float_rgb"] as! [NSNumber]).map { $0.doubleValue }
            let ch = panelChannels(rf: a[0], gf: a[1], bf: a[2])
            let want = tc["expected"] as! [String: Any]
            let got: [String: Int] = [
                "r": ch.r, "g": ch.g, "bl": ch.bl, "h": ch.h, "s": ch.s, "b": ch.b,
                "c": ch.c, "m": ch.m, "y": ch.y, "k": ch.k,
            ]
            for (key, value) in got {
                let pinned = corpusInt(want[key])!
                #expect(value == pinned,
                        "color_convert '\(name)': panel_channels.\(key) is \(value), corpus pins \(pinned)")
            }
            #expect(ch.hex == want["hex"] as! String,
                    "color_convert '\(name)': panel_channels.hex is \(ch.hex)")
        default:
            Issue.record("Unknown color_convert function: \(tc["function"]!)")
        }
    }
}

/// The `.hsb`-represented colour is the case the shared corpus CANNOT reach: a
/// fixture vector is a float RGB triple, while `Color.toHsba()` on a `.hsb`
/// short-circuits and hands back the h/s/b it was constructed with, never
/// touching RGB at all. That short-circuit is exactly what the overlay used to
/// read, so it needs its own pin here.
///
/// The two colours are the two reachable `.hsb` producers: a colour-bar click
/// (`ColorBarView.colorAt`, before it was converged onto `hsbToRgb`) and
/// Complement (`ColorPanel.dispatch`, `.hsb` in BOTH ports). The expected values
/// are `rgbToHsb` of the quantised triple, which is what Rust's
/// `build_live_panel_overrides` answers for the same colour.
@Test func panelChannelsQuantisesBeforeConvertingAnHsbColor() {
    // A colour-bar pixel (x=1, y=1 of a 200x64 bar): hue 1.8°, s 3.125%,
    // b 99.375% as the bar's own parameterisation produces it. The stored
    // triple reads hue 2; the 8-bit grid the panel displays on reads 7.
    let barPixel = Color.hsb(h: 1.8, s: 0.03125, b: 0.99375, a: 1.0)
    let bar = panelChannels(for: barPixel)
    #expect((bar.r, bar.g, bar.bl) == (253, 246, 245))
    #expect((bar.h, bar.s, bar.b) == (7, 3, 99))
    #expect(bar.hex == "fdf6f5")

    // Complement of #0477cc: hue rotated 180°, kept as `.hsb` by BOTH ports, so
    // this one diverged on the derivation alone. The stored triple reads hue 26;
    // the quantised triple (204, 89, 4) reads 25.
    let complement = Color.hsb(h: 25.5, s: 0.9803921568627452, b: 0.8, a: 1.0)
    let comp = panelChannels(for: complement)
    #expect((comp.r, comp.g, comp.bl) == (204, 89, 4))
    #expect((comp.h, comp.s, comp.b) == (25, 98, 80))
    #expect(comp.hex == "cc5904")

    // And the derivation is the corpus's derivation, not a second copy of it:
    // the `Color` entry point must agree with the float-triple entry point on
    // every channel, for a `.hsb` colour too.
    let (rf, gf, bf, _) = barPixel.toRgba()
    #expect(bar == panelChannels(rf: rf, gf: gf, bf: bf))
}

/// The colour bar must produce the same COLOUR VALUE in both ports, not merely
/// the same channel readings once the panel has re-derived them.
///
/// Rust's `render_color_bar` maps the pointer through `hsb_to_rgb` and stores
/// `Color::rgb` of the quantised triple. This port stored `Color.hsb` of the
/// float h/s/b instead, so the two ports' documents held different colours for
/// the same click — and the float path that closes the gap is not even the same
/// float path (`hsbToRgbComponents`' hi/f/p/q/t form vs `hsbToRgb`'s c/x/m
/// form), so "they agree after rounding" was never something to rely on.
///
/// Also pins the CLAMPING, which differed in kind: Rust clamps the derived hue
/// to 0...360 and the vertical parameter to 0...1, while this port clamped the
/// pixel coordinates to width-1 / height-1 first. A drag that leaves the bar
/// below its bottom edge is the visible case — Rust answers black, and this port
/// used to answer 2% brightness.
@Test func colorBarProducesTheQuantisedRgbBothPortsStore() {
    // Bar geometry as Rust hardcodes it: 200 wide, 64 tall.
    let w: CGFloat = 200, h: CGFloat = 64

    // x=1, y=1: hue 1.8°, sat 3.125%, brightness 99.375%. hsbToRgb of that
    // triple is (253, 246, 245) — the same three bytes Rust stores.
    let (r, g, b, a) = ColorBarView.colorAt(x: 1, y: 1, width: w, height: h).toRgba()
    #expect((quantise8(r), quantise8(g), quantise8(b)) == (253, 246, 245))
    #expect(a == 1.0)
    // And it is stored AS rgb, so nothing downstream can re-read a float h/s/b.
    #expect(ColorBarView.colorAt(x: 1, y: 1, width: w, height: h)
                == Color.rgb(r: 253.0 / 255.0, g: 246.0 / 255.0, b: 245.0 / 255.0, a: 1.0))

    // Bottom edge and below: brightness clamps to 0, i.e. black — not the 2%
    // that clamping the coordinate to height-1 used to leave behind.
    for y in [h, h + 40] {
        let c = ColorBarView.colorAt(x: 30, y: y, width: w, height: h)
        #expect(c == Color.rgb(r: 0, g: 0, b: 0, a: 1.0), "y=\(y) should be black")
    }
    // Right edge: hue clamps to 360, which hsbToRgb's last arm reads as red —
    // at the bar's waist, where saturation is full and brightness is 80%.
    #expect(ColorBarView.colorAt(x: w, y: h / 2, width: w, height: h)
                == Color.rgb(r: 204.0 / 255.0, g: 0, b: 0, a: 1.0))
    #expect(ColorBarView.colorAt(x: w + 10, y: h, width: w, height: h)
                == Color.rgb(r: 0, g: 0, b: 0, a: 1.0))
    // Top-left is white (saturation 0, brightness 100).
    #expect(ColorBarView.colorAt(x: 0, y: 0, width: w, height: h)
                == Color.rgb(r: 1.0, g: 1.0, b: 1.0, a: 1.0))
    // A zero-width bar must not divide by zero (Rust's `width.max(1.0)`).
    #expect(ColorBarView.colorAt(x: 0, y: 0, width: 0, height: h)
                == Color.rgb(r: 1.0, g: 1.0, b: 1.0, a: 1.0))
}

// MARK: - Expression-language conformance (shared corpus)

/// Loads the compiled corpus from test_fixtures/expressions/conformance.json
/// (generated from workspace/tests/expressions.yaml — the same corpus the
/// Python conformance test reads) and asserts this app's evaluator produces the
/// expected result type and value for every case. Pins cross-language
/// expression equivalence, including the closure lexical-scoping contract.
@Test func expressionConformance() throws {
    let raw = readFixture("expressions/conformance.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let data = raw.data(using: .utf8)!
    let cases = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    var failures: [String] = []
    for tc in cases {
        let expr = tc["expr"] as! String
        // Build the eval context from the optional state/data namespaces.
        var ctx: [String: Any] = [:]
        if let s = tc["state"] { ctx["state"] = s }
        if let d = tc["data"] { ctx["data"] = d }

        let result = evaluate(expr, context: ctx)
        let ty = tc["type"] as! String
        let expected = tc["expected"]

        let ok: Bool
        switch ty {
        case "null":
            if case .null = result { ok = true } else { ok = false }
        case "bool":
            if case .bool(let b) = result { ok = b == (expected as! Bool) } else { ok = false }
        case "number":
            if case .number(let n) = result {
                ok = abs(n - corpusNumber(expected)!) < 1e-9
            } else { ok = false }
        case "string":
            if case .string(let s) = result { ok = s == (expected as! String) } else { ok = false }
        case "color":
            if case .color(let c) = result { ok = c == (expected as! String) } else { ok = false }
        case "list":
            // The VALUE, not only the type (row 75): a list case passed on any
            // list until 2026-11-07, in every runner.
            if case .list(let items) = result {
                ok = NSArray(array: items.map { $0.value }).isEqual(to: expected as? [Any] ?? [])
            } else { ok = false }
        default:
            Issue.record("Unknown expected type \(ty) for expr \(expr)")
            continue
        }
        if !ok {
            failures.append("  \(expr) -> expected \(ty) \(expected ?? "null"), got \(result)")
        }
    }
    #expect(failures.isEmpty,
        "expression conformance failures (\(failures.count) of \(cases.count)):\n\(failures.joined(separator: "\n"))")
}

// MARK: - Concept-generator conformance (shared corpus)

/// Loads test_fixtures/concepts/conformance.json (compiled from
/// workspace/concepts/*.yaml + workspace/tests/concepts.yaml). Evaluates each
/// concept's generator expression with its parameters bound under `param` and
/// asserts the resulting [x,y] points match the expected geometry (1e-9). A
/// generator is just an expression, so this reuses the evaluator. See CONCEPTS.md.
@Test func conceptConformance() throws {
    // A number, never a bool, as Rust's `as_f64()` reads (row 251).
    func num(_ v: Any?) -> Double? { corpusNumber(v) }

    let raw = readFixture("concepts/conformance.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let data = raw.data(using: .utf8)!
    let cases = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    var failures: [String] = []
    for tc in cases {
        let concept = tc["concept"] as? String ?? "?"
        let generator = tc["generator"] as! String
        let params = tc["params"] as! [String: Any]

        let result = evaluate(generator, context: ["param": params])
        guard case .list(let items) = result else {
            failures.append("\(concept): generator returned non-list")
            continue
        }
        let expected = tc["expected"] as! [[Any]]
        if items.count != expected.count {
            failures.append("\(concept): point count — expected \(expected.count), got \(items.count)")
            continue
        }
        for (i, pair) in zip(items, expected).enumerated() {
            let (item, exp) = pair
            guard let coords = item.value as? [Any], coords.count == 2,
                  let px = num(coords[0]), let py = num(coords[1]) else {
                failures.append("\(concept) point \(i): not a 2-element numeric list")
                continue
            }
            guard let ex = num(exp[0]), let ey = num(exp[1]) else {
                failures.append("\(concept) point \(i): malformed expected")
                continue
            }
            if abs(px - ex) >= 1e-9 || abs(py - ey) >= 1e-9 {
                failures.append("\(concept) point \(i): expected (\(ex), \(ey)), got (\(px), \(py))")
            }
        }
    }
    #expect(failures.isEmpty,
        "concept conformance failures:\n\(failures.joined(separator: "\n"))")
}

// MARK: - Concept-fitter conformance (shared corpus)

/// Loads test_fixtures/concept_fitters/conformance.json (compiled from
/// workspace/concepts/*.yaml + workspace/tests/concept_fitters.yaml). For each
/// case, evaluates the concept's `fitter` expression with the case's points
/// bound under `shape.points` and asserts the result matches `expected` — `null`
/// for no match, else the flat `[params..., cx, cy, rotation]` list (1e-9). A
/// fitter is the dual of the generator and just an expression, so this reuses
/// the evaluator — pinning concept DETECTION across all apps (CONCEPTS.md §10).
/// The production promote handler runs exactly this and bakes the recovered
/// values into the op. Mirrors Rust `fitters_conformance`.
@Test func fittersConformance() throws {
    // A number, never a bool, as Rust's `as_f64()` reads (row 251).
    func num(_ v: Any?) -> Double? { corpusNumber(v) }

    let raw = readFixture("concept_fitters/conformance.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let data = raw.data(using: .utf8)!
    let cases = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    var failures: [String] = []
    for tc in cases {
        let concept = tc["concept"] as? String ?? "?"
        let fitter = tc["fitter"] as! String
        // Bind the input vertices under `shape.points`, exactly as the production
        // promote handler does at detect time.
        let ctx: [String: Any] = ["shape": ["points": tc["points"] as! [Any]]]
        let result = evaluate(fitter, context: ctx)

        // A `null` expected ⇒ no match: the fitter must evaluate to `.null`. JSON
        // null decodes to NSNull, so distinguish it from the list form.
        let expected = tc["expected"]
        if expected == nil || expected is NSNull {
            if case .null = result {} else {
                failures.append("\(concept): expected no match (null), got \(result)")
            }
            continue
        }
        guard case .list(let items) = result else {
            failures.append("\(concept): expected a list, got non-list \(result)")
            continue
        }
        let exp = expected as! [Any]
        if items.count != exp.count {
            failures.append("\(concept): result arity \(items.count) != expected \(exp.count)")
            continue
        }
        for (i, pair) in zip(items, exp).enumerated() {
            let (item, e) = pair
            guard let got = num(item.value) else {
                failures.append("\(concept) output[\(i)]: non-numeric \(item.value)")
                continue
            }
            guard let want = num(e) else {
                failures.append("\(concept) output[\(i)]: malformed expected \(e)")
                continue
            }
            if abs(got - want) >= 1e-9 {
                failures.append("\(concept) output[\(i)]: expected \(want), got \(got)")
            }
        }
    }
    #expect(failures.isEmpty,
        "concept-fitter conformance failures:\n\(failures.joined(separator: "\n"))")
}

/// CONCEPTS.md §10 — the generator and fitter are inverses (the round-trip
/// property). Generate a `regular_polygon`'s vertices, feed them back through the
/// SAME concept's fitter, and assert it recovers `[sides, radius, 0, 0, 0]`
/// (canonical placement: origin-centred, first vertex on +x ⇒ rotation 0). Both
/// expressions are read from the compiled registry, so this pins that a concept's
/// two halves agree. Mirrors Rust `generator_fitter_round_trip`.
@Test func generatorFitterRoundTrip() throws {
    // A number, never a bool, as Rust's `as_f64()` reads (row 251).
    func num(_ v: Any?) -> Double? { corpusNumber(v) }

    let ws = WorkspaceData.load()
    let concept = ws?.concept("regular_polygon")
    let generator = concept?["generator"] as! String
    let fitter = concept?["fitter"] as! String

    for (sides, radius) in [(6.0, 50.0), (4.0, 10.0), (5.0, 25.0)] {
        // Generate the canonical points.
        let gres = evaluate(generator, context: ["param": ["sides": sides, "radius": radius]])
        guard case .list(let gitems) = gres else {
            Issue.record("generator returned non-list for sides=\(sides)"); continue
        }
        let pts: [[Double]] = gitems.compactMap { item in
            guard let coords = item.value as? [Any], coords.count == 2,
                  let x = num(coords[0]), let y = num(coords[1]) else { return nil }
            return [x, y]
        }
        // Fit them back.
        let fres = evaluate(fitter, context: ["shape": ["points": pts]])
        guard case .list(let fitems) = fres else {
            Issue.record("fitter returned non-list for sides=\(sides)"); continue
        }
        let nums = fitems.map { num($0.value) ?? Double.nan }
        let expected = [sides, radius, 0.0, 0.0, 0.0]
        #expect(nums.count == expected.count, "fitter arity for sides=\(sides)")
        if nums.count == expected.count {
            for (i, (g, e)) in zip(nums, expected).enumerated() {
                #expect(abs(g - e) < 1e-9,
                        "round-trip sides=\(sides) radius=\(radius) output[\(i)]: expected \(e), got \(g)")
            }
        }
    }
}

// MARK: - Concept-operation conformance (shared corpus)

/// Loads test_fixtures/concept_operations/conformance.json (compiled from
/// workspace/concepts/*.yaml + workspace/tests/concept_operations.yaml). For each
/// case, evaluates the operation's `set:` expressions with the case's params
/// bound under `param` and asserts the resolved value of each changed param
/// matches the expected change (1e-9). An operation's effect is just expression
/// evaluation, so this reuses the evaluator — pinning concept-operation
/// RESOLUTION across all apps (CONCEPTS.md §9). The production handler bakes
/// exactly these resolved `changes` into the op (value-in-op), so the gate also
/// pins what gets journaled. Mirrors Rust `operations_conformance`.
@Test func operationsConformance() throws {
    let raw = readFixture("concept_operations/conformance.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let data = raw.data(using: .utf8)!
    let cases = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    // A number, never a bool, as Rust's `as_f64()` reads (row 251).
    func num(_ v: Any?) -> Double? { corpusNumber(v) }

    var failures: [String] = []
    for tc in cases {
        let concept = tc["concept"] as? String ?? "?"
        let op = tc["op"] as? String ?? "?"
        // Bind the current params under the `param` namespace (the generator's
        // namespace), exactly as the production handler does at resolve time.
        let params = tc["params"] as! [String: Any]
        let ctx: [String: Any] = ["param": params]

        let set = tc["set"] as! [String: Any]
        let expected = tc["expected"] as! [String: Any]
        for (name, exprAny) in set {
            let src = exprAny as! String
            let result = evaluate(src, context: ctx)
            guard case .number(let got) = result else {
                failures.append("\(concept)/\(op) param \(name): non-numeric result \(result)")
                continue
            }
            guard let want = num(expected[name]) else {
                failures.append("\(concept)/\(op): expected has no \(name)")
                continue
            }
            if abs(got - want) >= 1e-9 {
                failures.append("\(concept)/\(op) param \(name): expected \(want), got \(got)")
            }
        }
    }
    #expect(failures.isEmpty,
        "concept-operation conformance failures:\n\(failures.joined(separator: "\n"))")
}

// MARK: - Concept-constraint conformance (shared corpus)

/// Loads test_fixtures/concept_constraints/conformance.json (compiled from
/// workspace/concepts/*.yaml + workspace/tests/concept_constraints.yaml). For each
/// case, evaluates each constraint's `check` expression with the case's params
/// bound under `param` and collects the constraints whose result is NOT truthy
/// (`Value.toBool`, the same truthiness `if` uses) — the violations, in declared
/// order — then asserts they match `expected`. A constraint is just a boolean
/// expression, so this reuses the evaluator — pinning concept CHECKING across all
/// apps (CONCEPTS.md §11). Checking is advisory + read-only (no op-log verb).
/// Mirrors Rust `constraints_conformance`.
@Test func constraintsConformance() throws {
    let raw = readFixture("concept_constraints/conformance.json")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let data = raw.data(using: .utf8)!
    let cases = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]

    var failures: [String] = []
    for tc in cases {
        let concept = tc["concept"] as? String ?? "?"
        // Bind the current params under the `param` namespace, exactly as the
        // checker does at view-build time.
        let params = tc["params"] as! [String: Any]
        let ctx: [String: Any] = ["param": params]

        let constraints = tc["constraints"] as! [[String: Any]]
        let violated: [String] = constraints.compactMap { c in
            let check = c["check"] as! String
            return evaluate(check, context: ctx).toBool() ? nil : (c["id"] as? String ?? "?")
        }
        let expected: [String] = (tc["expected"] as! [Any]).map { $0 as? String ?? "?" }
        if violated != expected {
            failures.append("\(concept): expected violations \(expected), got \(violated)")
        }
    }
    #expect(failures.isEmpty,
        "concept-constraint conformance failures:\n\(failures.joined(separator: "\n"))")
}

// MARK: - Concept registry (increment 3a)

/// The concept packs are bundled into workspace.json and loadable via
/// WorkspaceData. Registry -> evaluator round-trip confirms the bundled
/// generator yields geometry. See CONCEPTS.md §6/§7.
@Test func conceptRegistry() throws {
    guard let ws = WorkspaceData.load() else {
        Issue.record("workspace failed to load")
        return
    }
    let gear = ws.concept("gear")
    #expect(gear != nil)
    #expect((gear?["closed"] as? Bool) == true)
    #expect(((gear?["generator"] as? String) ?? "").contains("mod("))
    #expect(ws.concept("no_such_concept") == nil)

    guard let poly = ws.concept("regular_polygon"),
          let generator = poly["generator"] as? String else {
        Issue.record("regular_polygon not registered")
        return
    }
    let result = evaluate(generator, context: ["param": ["sides": 4, "radius": 10]])
    guard case .list(let items) = result else {
        Issue.record("generator did not return a list")
        return
    }
    #expect(items.count == 4)
}

// MARK: - Generated live element (concept instance, CONCEPTS.md 3b)

@Test func generatedLiveVariantRoundTripsAndSerializes() throws {
    let ge = GeneratedElem(
        conceptId: "regular_polygon",
        params: ["sides": 6, "radius": 50], name: nil,
        id: "poly1")
    let layer = Layer(name: "Layer", children: [.live(.generated(ge))])
    let doc = Document(layers: [layer], artboards: [])

    let json = documentToTestJson(doc)
    #expect(json.contains("\"kind\":\"generated\""))
    #expect(json.contains("\"concept\":\"regular_polygon\""))
    #expect(json.contains("\"params\""))

    // test_json round-trip (parse → emit byte-identical).
    let back = testJsonToDocument(json)
    #expect(documentToTestJson(back) == json)

    // binary round-trip.
    let bytes = documentToBinary(doc, compress: false)
    let backBin = try binaryToDocument(bytes)
    #expect(documentToTestJson(backBin) == json)
}

@Test func generatedEvaluatesViaConceptResolver() {
    struct OneConcept: ElementResolver {
        func resolve(_ id: ElementRef) -> Element? { nil }
        func resolveConcept(_ conceptId: String) -> ConceptDef? {
            conceptId == "regular_polygon"
                ? ConceptDef(generator: "map(range(0, param.sides), fun i -> "
                    + "let a = 360 * i / param.sides in "
                    + "[param.radius * cos(a), param.radius * sin(a)])", closed: true)
                : nil
        }
    }
    let ge = GeneratedElem(conceptId: "regular_polygon", params: ["sides": 4, "radius": 10], name: nil)
    var visiting = VisitSet()
    let ps = rings(ge.evaluateWith(OneConcept(), &visiting))
    #expect(ps.count == 1)
    #expect(ps.first?.count == 4)
    if let p0 = ps.first?.first {
        #expect(abs(p0.0 - 10.0) < 1e-9 && abs(p0.1) < 1e-9)
    }
    var v2 = VisitSet()
    #expect(rings(ge.evaluateWith(NullResolver(), &v2)).isEmpty)
}

// MARK: - Concept render wiring (CONCEPTS.md 3b)

/// The production render resolver resolves concept packs from the bundled
/// workspace registry, so a placed Generated instance evaluates its concept's
/// geometry on the canvas render path. Mirrors the Rust render-wiring test.
@Test func renderResolverResolvesConcepts() {
    let resolver = RebuildResolver(document: Document())
    let def = resolver.resolveConcept("regular_polygon")
    #expect(def != nil)
    #expect((def?.generator.contains("cos(")) == true)
    #expect(resolver.resolveConcept("no_such_concept") == nil)

    let ge = GeneratedElem(conceptId: "regular_polygon",
                           params: ["sides": 4, "radius": 10], name: nil)
    var visiting = VisitSet()
    let ps = rings(ge.evaluateWith(resolver, &visiting))
    #expect(ps.count == 1)
    #expect(ps.first?.count == 4)
}

// MARK: - Gesture equivalence corpus (CROSS_LANGUAGE_TESTING.md §3a)
//
// Mirrors the OPERATION corpus above, but drives the CanvasTool seam — raw
// pointer events through a YamlTool — instead of opApply. A gesture fixture
// replays a sequence of pointer events against a tool built from the workspace
// spec and serializes the resulting document, asserting BYTE-EQUAL to the
// Rust-authored golden.
//
// Identity-view convention: the Model is loaded with the default (identity)
// view (zoomLevel == 1.0, viewOffsetX/Y == 0.0), so the event x/y ARE document
// coordinates (pointerPayload computes doc_x == x in that case). shift/alt
// default to false; `dragging` defaults to false on move events.
//
// Self-bracketing: each tool that mutates the document does its own
// doc.snapshot (e.g. rect.yaml's on_mouseup), so the gesture runner does NOT
// wrap events in beginTxn/commitTxn — unlike the operation runner, which owns
// the transaction bracket. Mirrors Rust's run_gesture_model / assert_gesture_test.

/// The list of gesture fixture files under `test_fixtures/gestures/`.
/// Inc-1 was just the rectangle-draw gesture; inc-2 adds the five additional
/// draw tools (line, ellipse, rounded_rect, polygon, star), each replaying the
/// same press(10,20)->drag(110,70)->release(110,70) gesture as draw_rect.
private let gestureFixtures = [
    "draw_rect.json",
    // INVISIBLE (2026-10-17): every hit walker skips a hidden path, set up
    // through `setup_test_json` because SVG cannot carry a hidden element.
    "hidden_paths_are_not_hit.json",
    // VIEWSEED: the same Rect drag at a NON-identity view (zoom 2, offset
    // (-100, -50)). Every other gesture vector runs at the identity view, where
    // the screen->doc conversion in pointerEventPayload is algebraically the
    // identity and a tool that skipped it would still pass. See
    // CORPUS_CENSUS.md §5.7.
    "draw_rect_zoomed.json",
    "draw_line.json",
    "draw_ellipse.json",
    "draw_ellipse_shift.json",
    "draw_rect_shift.json",
    // SHIFTZOOM: the same two Shift drags at zoom 1.5, where the doc-space
    // anchor is NOT dyadic. The pair above runs at zoom 1, where every anchor
    // is an exact integer and a commit that RECOVERS the constrained side by
    // re-subtracting the anchor happens to be exact — which is why
    // SHIFTCONSTRAIN shipped a Shift that only drew a true circle/square at
    // 100% zoom. Both cases carry `expected_exact`, since the 4-dp canonical
    // golden cannot see the one-ulp gap between rx and ry.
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
    // Selection-family (§5 rec 4): click-select drives the selection tool's
    // doc-space hit_test (which element is under the point) — the cross-app
    // hit-test parity gate. Click center of rect0 -> path [0,0].
    "select_click.json",
    // D4 (SCOPE-effective-locked.md §3): click-select on a document whose
    // LAYERS overlap. Every other selection-family vector is single-layer,
    // where a forward and a reversed layer walk are the same walk. This port
    // and the live Python reference already walk layers reversed; Rust did
    // not. Press at doc(36,36) is inside both the Background rect and the
    // Foreground circle; topmost-first means [1, 0].
    "select_click_multi_layer.json",
    // O1.2c (flask's third harness run): click-select where the largest FILLED
    // element is FIRST in document order and a group spanning the same region
    // is LAST, so a within-layer forward walk and a reversed one give different
    // answers. `select_click` and `select_click_multi_layer` both press where
    // only one child of a layer contains the point, so neither can see the
    // CHILDREN loop's order; measured in Rust, dropping that loop's `.rev()`
    // left the whole suite green without this vector. The S-B harness's chooser
    // reads this vector's expected JSON as the app's own answer, so its mirror
    // of the topmost-at-point rule is checked against a live hit test rather
    // than against the reference's source.
    "select_click_topmost_over_largest_filled.json",
    // Marquee-select (§5 rec 4): press on EMPTY space (hit_test==null) enters
    // marquee mode; mouseup commits doc.select_in_rect over the normalized
    // marquee bounds. Drag encloses both rects -> [0,0]+[0,1].
    "select_marquee.json",
    "select_marquee_in_scaled_group.json",
    // Blob Brush paint with an app-level fill precondition (the
    // hollow-blob regression gate). The case sets `app_state`:
    // {fill_color:#ff0000, blob_brush_size:10}, which the runner routes
    // through the production `YamlTool.syncAppState` bridge before the
    // gesture — exactly as the canvas does on every dispatch. The
    // committed Path MUST carry fill=red; before the bridge existed the
    // blob committed fill=nil (hollow). Pins the white/null fill contract
    // cross-language. See BLOB_BRUSH_TOOL.md.
    "blob_paint_fill.json",
    // Paintbrush paint with app-level options (the paintbrush_*
    // disconnect gate). app_state sets paintbrush_fidelity:3 (=>
    // fit_error 5.0, a SMOOTHED fit) + paintbrush_fill_new_strokes:true
    // + fill_color, routed through syncAppState. The committed Path must
    // be filled blue AND smoothed; before the paintbrush_* keys were
    // bridged the live tool used fit_error=0 (no smoothing) and dropped
    // the fill. See PAINTBRUSH_TOOL.md.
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
    // whose `transform` is translate(300,300) — so it RENDERS at doc
    // 300..372. The sweep runs at doc y=50 from x=50 to x=150, i.e. the
    // painted region is x 45..155 / y 45..55, which does not come within 145
    // units of where that blob is drawn. The correct document therefore has
    // TWO children: the existing blob untouched, plus a new blob at the
    // painted location.
    //
    // What the transform-blind code produced: the match test ran
    // `pathToPolygonSet(pe.d)` on the RAW `d` (0..72), which DOES overlap the
    // sweep, so the two merged into ONE child whose `d` was the doc-space
    // union pushed back through no matrix at all — one child, and the new ink
    // drawn offset by the matrix's (300, 300) from where the artist put it.
    // See transcripts/BLOB_BRUSH_TOOL.md §Transform.
    "blob_transform_no_merge.json",
    // The POSITIVE half of the pair above, and the only gate in the corpus
    // that can see `jas:tool-origin` survive an SVG IMPORT. The setup is the
    // same square 0..72 with the transform removed, so it sits exactly under
    // the sweep and the merge is CORRECT: one child, the union, at doc
    // x 0..155.
    //
    // `tool_origin` is not a key of the canonical test JSON, so no
    // serialization gate can observe it directly; the merge is the only
    // behaviour that depends on it, which makes this fixture the sole reader.
    // It caught `normalizeElement` rebuilding an imported Path field-by-field
    // WITHOUT `toolOrigin`, so every path opened from a file reached the tool
    // untagged and Swift never merged where Rust did.
    "blob_import_merge.json",
    // The n == 1 arm WITH a matrix — the only gate whose merged `d` is written
    // THROUGH a matrix, so the only one the inverse write-back can be seen
    // through (mutation-proved: dropping the inverse fails gestureCorpus on
    // this vector and nothing else). Same setup as
    // blob_transform_no_merge (local square 0..72, translate(300,300), so
    // drawn at doc 300..372); this sweep runs at doc y=336 from x=320 to
    // x=420, which DOES cross it. One child results, keeping the source's id
    // and its matrix, and `d` must come back in the source's LOCAL space: the
    // square unioned with the sweep mapped through the inverse, spanning local
    // x 0..125, y 0..72.
    //
    // Without the inverse the union is written in document coordinates and the
    // whole element is then drawn through translate(300,300) on top of that —
    // offset by (300, 300) from where it belongs — while every field-list test
    // still passes: they graft the source's `d` onto the output and never look
    // at it.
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
    // A corner hit WHERE IT IS DRAWN, through a scaled group (2026-10-16);
    // see the Rust list's comment on the same entry.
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
]

/// Apply a gesture fixture's optional `app_state` precondition onto the
/// model's app-level state so the production `YamlTool.syncAppState` bridge
/// (run at the top of every `dispatch`) delivers it to the tool store — the
/// SAME path the live canvas uses, NOT a test-only store poke.
///
/// `fill_color` / `stroke_color` map onto the model's default fill / stroke
/// (where the Color panel writes them) by the exact INVERSE of the
/// production bridge: `syncAppState` publishes `defaultFill ?? "#ffffff"`,
/// so a fixture value of `"#ffffff"` means "the nil-fallback" and stages
/// NOTHING — staging it as a real white defaultFill would make fall-through
/// commits (rect.yaml's deliberate fill/stroke omission) diverge from the
/// live app, which the S2 recorder pilot caught byte-for-byte. (A recording
/// made after genuinely picking white is refused by the record-stop
/// fidelity check on the Rust side, so the sentinel is unambiguous in the
/// corpus.) The remaining bridged keys ride `model.stateStore` (where the
/// Brushes / blob / wand options panels write them); the allowlist is the
/// production `bridgedStateKeys` set. Mirrors Rust's
/// `tool.sync_global_state(app_state)` precondition in `run_gesture_model`.
private func applyGestureAppState(_ appState: [String: Any], to model: Model) {
    for (k, v) in appState {
        switch k {
        case "fill_color":
            if let hex = v as? String, hex != "#ffffff", let c = Color.fromHex(hex) {
                model.defaultFill = Fill(color: c)
            }
        case "stroke_color":
            if let hex = v as? String, hex != "#ffffff", let c = Color.fromHex(hex) {
                model.defaultStroke = Stroke(color: c)
            }
        default:
            if bridgedStateKeys.contains(k), !(v is NSNull) {
                model.stateStore.set(k, v)
            }
            // non-bridged keys are ignored (allowlist)
        }
    }
}

/// Build a minimal ToolContext for replaying gestures: a YamlTool reads only
/// `ctx.model` and `ctx.requestUpdate` on the pointer path, so the hit-test
/// closures and overlay hook are inert stubs. Mirrors the makeCtx helper used
/// across the tool tests.
private func gestureToolContext(_ model: Model) -> ToolContext {
    ToolContext(
        model: model,
        controller: Controller(model: model),
        hitTestSelection: { _ in false },
        hitTestHandle: { _ in nil },
        hitTestText: { _ in nil },
        hitTestPathCurve: { _, _ in nil },
        requestUpdate: {},
        drawElementOverlay: { _, _, _ in }
    )
}

/// Run a gesture fixture and return the resulting Model. Loads the setup SVG
/// into a Model under the default identity view, builds the tool from the
/// workspace spec (the same `loadYamlTool` path the running app uses), activates
/// it, then dispatches each event through the CanvasTool seam (onPress / onMove /
/// onRelease). Mirrors Rust `run_gesture_model`.
private func runGestureModel(_ tc: [String: Any], opening: Bool = false,
                             scriptStep: (([String: Any], Model) -> Void)? = nil) -> Model {
    // `setup_test_json` is the door for a setup SVG cannot carry (a hidden
    // element). Mirrors Rust `run_gesture_model`.
    //
    // `opening`: open the setup as a person does (`documentForOpen`, which
    // adds the at-least-one artboard), as Rust's engine replay and the
    // Windows level-2 run do. The script corpus needs it: "align to artboard"
    // on a document the bare codec opened has no artboard and falls back to
    // the selection, so it read back as plain "align right".
    let setup: Document
    if let name = tc["setup_test_json"] as? String {
        setup = testJsonToDocument(readFixture("expected/\(name)"))
    } else {
        let svg = readFixture("svg/\(tc["setup_svg"] as! String)")
        setup = opening ? documentForOpen(svg) : svgToDocument(svg)
    }
    let model = Model(document: setup)

    // The action runner's deterministic id source, for the same reason: a tool
    // that mints (the Artboard tool's drag) otherwise draws entropy, and no
    // golden could match it. Mirrors Rust `run_gesture_case` (2026-10-10).
    // Cleared when this function returns, after the last event.
    var ctr = 0
    setTestIdRng({ defer { ctr += 1 }; return ctr })
    defer { setTestIdRng(nil) }

    let toolId = tc["tool"] as! String
    guard let ws = WorkspaceData.load() else {
        fatalError("workspace.json failed to load")
    }
    // Never `releaseGlobally()` a test's pasteboard: the suite hangs on CI when
    // tests do (BareVerbLawTests says how that was found, 2026-12-02).
    let pasteboard = NSPasteboard.withUniqueName()
    guard var tool = scriptTool(toolId, in: ws, pasteboard: pasteboard) else {
        fatalError("workspace declares no tool '\(toolId)' (or it failed to parse)")
    }

    // Optional non-identity view seed (VIEWSEED) — before `activate`, since a
    // tool's on_enter may snapshot the view.
    seedCaseView(model, tc)
    seedCasePaint(model, tc)
    seedCaseSelection(model, tc)
    // Optional: the element whose mask is being edited.
    if let path = tc["editing_mask"] as? [NSNumber] {
        model.editingTarget = .mask(path.map(\.intValue))
        if tc["mask_isolated"] as? Bool == true { model.maskIsolationPath = path.map(\.intValue) }
    }

    let ctx = gestureToolContext(model)
    tool.activate(ctx)

    // Optional `app_state` precondition: stage the case's app-level state
    // (fill_color, blob_brush_*) onto the model, then route it through the
    // SAME production bridge the canvas uses (`YamlTool.syncAppState`) so the
    // corpus exercises the real path. A blob paint without this would commit
    // fill=nil (hollow). The per-dispatch `syncAppState` inside `dispatch`
    // re-applies it on every event too, but calling it explicitly here pins
    // the bridge as the single source even before the first event.
    if let appState = tc["app_state"] as? [String: Any] {
        applyGestureAppState(appState, to: model)
        (tool as? YamlTool)?.syncAppState(model)
    }

    for ev in tc["events"] as! [[String: Any]] {
        // An input script's PANEL or MENU step, at its place among the pointer
        // and key steps (a key-object script presses the canvas AFTER a panel
        // click). It runs with the deterministic id source paused, exactly as
        // panel steps ran when they could only follow the gesture.
        if ev["kind"] as? String == "script_step" {
            guard let run = scriptStep else {
                Issue.record("a script step reached a runner that takes none: \(ev)")
                continue
            }
            setTestIdRng(nil)
            run(ev, model)
            setTestIdRng({ defer { ctr += 1 }; return ctr })
            continue
        }
        // The Artboards panel's selection and anchor, re-read before EVERY
        // event as the canvas does (`CanvasSubwindow`); the tool writes them to
        // the model's store. Rust's `run_gesture_case_on` does the same.
        tool.setDocumentFacts(artboardToolFacts(model))
        // shift/alt default false; dragging defaults false on move.
        let shift = corpusFlag(ev["shift"])
        let alt = corpusFlag(ev["alt"])
        if ev["kind"] as? String == "key" {
            // A KEY event: an input script's key step at level 1, in the
            // engine's key order (`routeKey`). Mirrors Rust `replay_key`.
            let name = ev["key"] as! String
            let km = KeyMods(shift: shift, ctrl: corpusFlag(ev["ctrl"]), alt: alt)
            switch routeKey(name, km, toolTakes: { tool.capturesKeyboard() || tool.claimsKey($0) }) {
            case .deleteSelection:
                // The engine's Delete key: nothing selected, or a delete that
                // would orphan an instance, changes nothing (never a dialog).
                let doc = model.document
                if !doc.selection.isEmpty
                    && DependencyIndex.orphanedReferences(doc, doc.selection.map(\.path)).isEmpty {
                    model.editDocument(doc.deleteSelection())
                }
            case .toolKey(let k):
                // `ctrl` is the corpus's command chord: Cmd here, as the
                // canvas reads the key for a native tool.
                _ = tool.onKeyEvent(ctx, k, KeyMods(shift: shift, ctrl: km.ctrl, alt: alt, cmd: km.ctrl))
            case .action(let cmd):
                // An arrow's `nudge_selection`: the action's two effects on
                // this case's model (`doc.snapshot`, then the move op). Any
                // other bound caret key is not mirrored here, and says so.
                // Mirrors Rust `replay_key`.
                guard cmd.action == "nudge_selection" else {
                    Issue.record("key event \(ev): action \(cmd.action) is not mirrored at level 1")
                    break
                }
                let dx = cmd.params["dx"]?.number ?? 0, dy = cmd.params["dy"]?.number ?? 0
                if !model.document.selection.isEmpty && (dx != 0 || dy != 0) {
                    model.withTxn {
                        opApply(model, Controller(model: model), ["op": "move_selection", "dx": dx, "dy": dy])
                    }
                }
            case .undo:
                model.undo()
            case .redo:
                model.redo()
            case .selectTool(let id):
                tool.deactivate(ctx)
                guard let next = scriptTool(id, in: ws, pasteboard: pasteboard) else {
                    fatalError("workspace declares no tool '\(id)'")
                }
                tool = next
                tool.activate(ctx)
            case .unhandled:
                break
            case .badKey:
                Issue.record("key event \(ev): \(name) is not a key the engine takes")
            }
            continue
        }
        let x = corpusNumber(ev["x"])!
        let y = corpusNumber(ev["y"])!
        switch ev["kind"] as! String {
        case "press":
            // The canvas's press order (`CanvasSubwindow.mouseDown`): the Align
            // key-object intercept first, then the tool, then the key sync.
            // Screen to document through the view, as the canvas converts.
            let z = model.zoomLevel
            let docX = z == 0 ? x : (x - model.viewOffsetX) / z
            let docY = z == 0 ? y : (y - model.viewOffsetY) / z
            if alignKeyObjectPressIntercept(model: model, store: model.stateStore,
                                            docX: docX, docY: docY, shift: shift, alt: alt) {
                continue
            }
            tool.onPress(ctx, x: x, y: y, shift: shift, alt: alt)
            syncAlignKeyObjectFromSelection(model: model, store: model.stateStore)
        case "move":
            let dragging = corpusFlag(ev["dragging"])
            tool.onMove(ctx, x: x, y: y, shift: shift, alt: alt, dragging: dragging)
        case "release":
            tool.onRelease(ctx, x: x, y: y, shift: shift, alt: alt)
            syncAlignKeyObjectFromSelection(model: model, store: model.stateStore)
        case "double_click":
            // TESTING.md section 6: the double is its own step, after the
            // second press/release pair (the browser's `dblclick`), and goes
            // to the active tool's `onDoubleClick`, the canvas's call.
            tool.onDoubleClick(ctx, x: x, y: y)
        default:
            Issue.record("unknown gesture event kind: \(ev["kind"] ?? "nil")")
        }
    }
    return model
}

/// Seed the case's optional `selection` (a list of element paths, each selected
/// whole) before the tool activates: a tool that acts ON a selection does
/// nothing without one, and an SVG cannot carry it. Mirrors Rust
/// `seed_case_selection`.
private func seedCaseSelection(_ model: Model, _ tc: [String: Any]) {
    guard let paths = tc["selection"] as? [[NSNumber]] else { return }
    Controller(model: model).setSelection(paths.map { ElementSelection.all($0.map { $0.intValue }) })
}

/// Full-precision value of one named geometry field, for the `expected_exact`
/// assertion below. Deliberately a short, explicit table rather than a
/// reflective lookup: a fixture naming a field this list does not carry is a
/// fixture bug, and saying so loudly beats silently asserting nothing. Mirrors
/// Rust `gesture_exact_field`.
private func gestureExactField(_ el: Element, _ field: String) -> Double? {
    switch (el, field) {
    case (.ellipse(let e), "cx"): return e.cx
    case (.ellipse(let e), "cy"): return e.cy
    case (.ellipse(let e), "rx"): return e.rx
    case (.ellipse(let e), "ry"): return e.ry
    case (.rect(let r), "x"): return r.x
    case (.rect(let r), "y"): return r.y
    case (.rect(let r), "width"): return r.width
    case (.rect(let r), "height"): return r.height
    default: return nil
    }
}

/// OPTIONAL second assertion: `expected_exact`.
///
/// The canonical document JSON rounds every float to 4 decimal places, which is
/// right for a cross-language golden but blind to a one-ulp defect.
/// Shift-constrained drawing is exactly that kind of contract — a circle is a
/// circle only if rx and ry are the SAME double, and at a non-dyadic zoom a
/// commit that re-derives the radius from a coordinate misses by ~1e-14, which
/// the golden cannot show. This block names an element by path and pins chosen
/// fields at FULL precision.
///
/// The comparison is EXACT (`==` on Double), on the same reasoning as
/// `assertActionView`: both ports run the same IEEE-754 double operations on the
/// same inputs and the fixture literals are shortest-round-trip forms, so any
/// difference is a real divergence, not a formatting artifact. Cases without the
/// block are unaffected. Mirrors Rust `assert_gesture_exact`.
private func assertGestureExact(_ tc: [String: Any], _ doc: Document) {
    guard let exact = tc["expected_exact"] as? [String: Any] else { return }
    let name = tc["name"] as! String
    let path = (exact["path"] as! [NSNumber]).map { $0.intValue }
    guard let el = doc.tryGetElement(path) else {
        Issue.record("expected_exact: '\(name)' has no element at path \(path)")
        return
    }
    let fields = exact["fields"] as! [String: NSNumber]
    for (field, wantNum) in fields {
        let want = wantNum.doubleValue
        guard let got = gestureExactField(el, field) else {
            Issue.record("expected_exact: field \(field) is not readable on this element kind")
            continue
        }
        #expect(
            got == want,
            """
            Gesture test '\(name)': element \(path) field \(field) is \(got), \
            expected EXACTLY \(want) (delta \(got - want))
            """)
    }
}

/// Mirror of `assertOperationTest`: replay the gesture and compare the canonical
/// document JSON against the pinned golden, dumping EXPECTED/ACTUAL on mismatch.
/// Then apply the case's optional full-precision `expected_exact` pins.
/// Mirrors Rust `assert_gesture_test`.
private func assertGestureTest(_ tc: [String: Any]) {
    let name = tc["name"] as! String
    let expectedFile = tc["expected_json"] as! String
    let expected = readFixture("gestures/\(expectedFile)")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let model = runGestureModel(tc)
    // A drag keeps the document it started from to go back to. Kept past the
    // gesture, the next dialog to close goes back to it, and the work done
    // since is lost.
    #expect(!model.hasPreviewSnapshot, "\(name): the gesture is over and still keeps its first document")
    let document = model.document
    let actual = documentToTestJson(document)

    if actual != expected {
        print("=== EXPECTED (\(name)) ===")
        print(expected)
        print("=== ACTUAL (\(name)) ===")
        print(actual)
    }
    #expect(actual == expected, "Gesture test '\(name)' failed: canonical JSON mismatch")

    assertGestureExact(tc, document)
    // The Hand and Zoom tools change only the view, which no document golden
    // can witness. Mirrors Rust `assert_view_triple`.
    assertActionView(tc, model)
    // `expected_can_undo`: whether the gesture left an undo step (row 241).
    // The shared check `assertActionCanUndo` reads the same key, and names
    // the gesture corpus in its message (row 246).
    assertActionCanUndo(tc, model, kind: "Gesture")
    // `expected_undo_steps`: how many undo steps the gesture left, and that
    // undoing them all gives back the artwork it started from (row 526).
    if let want = tc["expected_undo_steps"] {
        let start = gestureStart(tc)
        #expect(drainUndo(model) == corpusInt(want), "Gesture test '\(name)': undo steps")
        #expect(artwork(model) == start, "Gesture test '\(name)': every step undone")
    }
}

/// Row 633: cutting a path carrying a radial gradient keeps its colours in
/// place — judged directly by the CoreGraphics picture before the cut, away
/// from the eraser's bite. Rust twin: `path_eraser_radial_keeps_picture_before_cut`.
@Test func pathEraserRadialKeepsPictureBeforeCut() throws {
    let raw = readFixture("gestures/path_eraser_cuts_radial_path.json")
    let cases = try #require(try JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [[String: Any]])
    let tc = try #require(cases.first)
    let setupName = try #require(tc["setup_test_json"] as? String)
    let beforeDoc = testJsonToDocument(readFixture("expected/\(setupName)"))
    let afterModel = runGestureModel(tc)
    let afterDoc = afterModel.document
    #expect(afterDoc.layers[0].children.count == 2,
            "the eraser must sever the radial V-path into two fragments")
    // CoreGraphics samples a radial gradient's LUT per output pixel; at 1x on a
    // reflected oval whose unrolled cycle count differs between the full V and
    // a single leg, that LUT grain is up to 7/255. Render at 4x (matching
    // BlendTests.swift's supersampling rule) and compare every point centre.
    let w = 204, h = 140, dots = 4
    func render(_ doc: Document) throws -> [UInt8] {
        let bw = w * dots, bh = h * dots
        let srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let cg = try #require(CGContext(data: nil, width: bw, height: bh, bitsPerComponent: 8, bytesPerRow: bw * 4,
                                        space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        cg.setFillColor(red: 1, green: 1, blue: 1, alpha: 1)
        cg.fill(CGRect(x: 0, y: 0, width: bw, height: bh))
        cg.translateBy(x: 0, y: CGFloat(bh))
        cg.scaleBy(x: CGFloat(dots), y: -CGFloat(dots))
        withCanvasRefResolver(DocResolver(doc)) {
            for layer in doc.layers { drawElement(cg, .layer(layer)) }
        }
        let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: bw * bh * 4)
        return Array(UnsafeBufferPointer(start: px, count: bw * bh * 4))
    }
    let before = try render(beforeDoc)
    let after = try render(afterDoc)
    // Compare every point strictly above y = 82 (at least 18 pt above the cut
    // caps at y = 100): both legs have identical geometry there, so every
    // radial colour must match the picture before the cut.
    var inked = 0
    var off = 0
    var maxDiff = 0
    for y in 0..<82 {
        for x in 0..<w {
            let i = ((y * dots + dots / 2) * (w * dots) + (x * dots + dots / 2)) * 4
            let a = (Int(before[i]), Int(before[i + 1]), Int(before[i + 2]))
            let b = (Int(after[i]), Int(after[i + 1]), Int(after[i + 2]))
            if a.0 < 250 || a.1 < 250 || a.2 < 250 || b.0 < 250 || b.1 < 250 || b.2 < 250 {
                inked += 1
            }
            let d = max(abs(a.0 - b.0), abs(a.1 - b.1), abs(a.2 - b.2))
            if d > maxDiff { maxDiff = d }
            if d > 4 {
                off += 1
            }
        }
    }
    #expect(inked > 500, "expected >500 inked pixels on the upper legs, got \(inked)")
    #expect(off == 0, "cut radial fragments differ from picture before cut: \(off) pixels differ of \(inked) inked (maxDiff=\(maxDiff))")
}

/// The document without its selection: what an undo step is about.
private func artwork(_ model: Model) -> String {
    documentToTestJson(model.document.replacing(selection: []))
}

/// The artwork a gesture case starts from.
private func gestureStart(_ tc: [String: Any]) -> String {
    var tc = tc
    tc["events"] = [[String: Any]]()
    return artwork(runGestureModel(tc))
}

/// Undo until nothing is left; how many steps there were.
private func drainUndo(_ model: Model) -> Int {
    var steps = 0
    while model.canUndo {
        model.undo()
        steps += 1
    }
    return steps
}

/// A case's events as a mouse delivers them: each dragging move in four frames.
/// The corpus writes most drags as one move, which cannot show a step per frame
/// (row 526). Mirrors Rust `in_frames`.
private func inFrames(_ events: [[String: Any]]) -> [[String: Any]] {
    var out: [[String: Any]] = []
    for e in events {
        if let prev = out.last, e["kind"] as? String == "move", corpusFlag(e["dragging"]) {
            for k in 1..<4 {
                var frame = e
                for axis in ["x", "y"] {
                    let (from, to) = (corpusNumber(prev[axis])!, corpusNumber(e[axis])!)
                    frame[axis] = NSNumber(value: from + (to - from) * Double(k) / 4)
                }
                out.append(frame)
            }
        }
        out.append(e)
    }
    return out
}

/// ONE DRAG, ONE UNDO STEP, over every drag of the gesture corpus, each in the
/// frames a mouse delivers (row 526; workspace/tools/README.md, "A pointer
/// gesture is one transaction"). One Undo gives back the artwork; so does Escape
/// before the release, and so does choosing another tool, and those two leave no
/// step. The Smooth tool keeps its work on both (SMOOTH_TOOL.md), as one step.
/// Mirrors Rust `gesture_corpus_one_drag_is_one_undo_step`.
@Test func gestureCorpusOneDragIsOneUndoStep() throws {
    var drags = 0
    for fixture in gestureFixtures {
        let data = readFixture("gestures/\(fixture)").data(using: .utf8)!
        for tc in try JSONSerialization.jsonObject(with: data) as! [[String: Any]] {
            let events = tc["events"] as! [[String: Any]]
            func count(_ kind: String) -> Int { events.filter { $0["kind"] as? String == kind }.count }
            let drag = events.contains { $0["kind"] as? String == "move" && corpusFlag($0["dragging"]) }
            if !drag || count("key") > 0 || count("double_click") > 0 { continue }
            drags += 1
            let (name, start, frames) = (tc["name"] as! String, gestureStart(tc), inFrames(events))
            func run(_ events: [[String: Any]]) -> (changed: Bool, steps: Int, back: Bool) {
                var tc = tc
                tc["events"] = events
                let model = runGestureModel(tc)
                let changed = artwork(model) != start
                let steps = drainUndo(model)
                return (changed, steps, artwork(model) == start)
            }
            let whole = run(frames)
            let want = tc["expected_undo_steps"].flatMap { corpusInt($0) } ?? (whole.changed ? 1 : 0)
            #expect(whole.steps == want && whole.back, "\(name): \(whole), not \(want) undo steps")
            // A case of several strokes ends more than one gesture.
            if count("press") > 1 { continue }
            let keeps = tc["tool"] as? String == "smooth"
            for (what, key) in [("Escape", "Escape"), ("another tool", "V")] {
                let cut = run(frames.dropLast() + [["kind": "key", "key": key], frames.last!])
                #expect(cut.changed == keeps && cut.steps == (keeps ? 1 : 0) && cut.back,
                        "\(name): \(what) before the release: \(cut)")
            }
        }
    }
    #expect(drags >= 60, "only \(drags) drags read from the corpus")
}

/// Inc-1 of the shared gesture-fixture corpus: replay each fixture's pointer
/// events through this app's CanvasTool seam and assert the resulting document
/// serializes byte-identically to the Rust-authored golden.
@Test func gestureCorpus() throws {
    for fixture in gestureFixtures {
        let json = readFixture("gestures/\(fixture)")
        let data = json.data(using: .utf8)!
        let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]
        for tc in tests {
            assertGestureTest(tc)
        }
    }
}

// MARK: - The copy payload (Edit > Copy, Ctrl+C)
//
// The bytes every app puts on the system clipboard. Mirrors Rust
// `copy_payload_corpus`; the expected files are Rust-written.
//
// The bytes agree. Until 2026-10-17 they agreed only in content: Rust's
// `document_to_svg` declared `xmlns:sodipodi` and `xmlns:jas` on every
// document and wrote a blank line after each element. Content is still
// checked on its own, so a byte red says which kind of disagreement it is.

/// The payload without its namespace declarations and blank lines: the two
/// ways the writers once disagreed.
private func payloadContent(_ svg: String) -> String {
    svg.replacingOccurrences(
        of: " xmlns:sodipodi=\"http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd\"", with: "")
        .replacingOccurrences(of: " xmlns:jas=\"urn:jas:1\"", with: "")
        .split(separator: "\n", omittingEmptySubsequences: false)
        .filter { !$0.allSatisfy(\.isWhitespace) }.joined(separator: "\n")
}

@Test func copyPayloadCorpus() throws {
    let cases = try JSONSerialization.jsonObject(
        with: readFixture("clipboard/copy_payload.json").data(using: .utf8)!) as! [[String: Any]]
    #expect(cases.count >= 7, "the copy-payload corpus lost cases: \(cases.count)")
    for c in cases {
        let name = c["name"] as! String
        // The whole parsed document: its originals and its pages are copied too.
        let doc = svgToDocument(readFixture("svg/\(c["setup_svg"] as! String)"))
            .replacing(selection: (c["select"] as! [[Int]]).map { ElementSelection.all($0) })
        let expected = (c["expected_svg"] as? String).map { readFixture("clipboard/\($0)") }
        let got = EditClipboard.selectionPayload(doc)
        if let e = expected {
            // The normaliser drops blank lines and two attributes, never an
            // element: a normaliser that emptied both sides would agree.
            let kept = e.split(separator: "\n").filter { !$0.allSatisfy(\.isWhitespace) }.count
            #expect(payloadContent(e).split(separator: "\n").count == kept && kept > 4,
                    "copy payload \(name): the normaliser dropped a line")
        }
        #expect(got.map(payloadContent) == expected.map(payloadContent), "copy payload content \(name)")
        if let expected = expected {
            #expect(got == expected, "copy payload bytes \(name)")
        } else {
            #expect(got == nil, "copy payload \(name): an empty selection has none")
        }
    }
}

// MARK: - The input scripts (docs/TESTING.md section 6)
//
// One script per spec item, shared by level 1 (each port's core, here) and
// level 2 (each live app). Its pointer steps are gesture events, so it replays
// through the gesture runner; any other step is REFUSED by name until this
// runner can replay it, and a script must end on a document read.
private let scriptFixtures = ["paragraph.left_indent.json", "paragraph.right_indent.json", "paragraph.first_line_indent.json", "paragraph.space_before.json", "paragraph.space_after.json", "paragraph.hyphenate.json", "paragraph.bullets.json", "paragraph.numbered_list.json", "paragraph.justify_left.json", "paragraph.justify_center.json", "paragraph.justify_right.json", "paragraph.justify_all.json", "stroke.cap_round.json", "stroke.join_bevel.json", "stroke.align_center.json", "paragraph.align_left.json", "boolean.expand.json", "distribute.horizontal_spacing.json", "distribute.vertical_spacing.json", "distribute.right.json", "distribute.top.json", "distribute.bottom.json", "boolean.merge.json", "boolean.divide.json", "boolean.trim.json", "boolean.crop.json", "boolean.subtract_back.json", "character.vertical_scale.json", "character.baseline_shift.json", "character.character_rotation.json", "align.top.json", "align.bottom.json", "distribute.vertical_center.json", "distribute.left.json", "boolean.exclude.json", "stroke.start_arrowhead.json", "stroke.end_arrowhead.json", "align.right.json", "align.right_to_artboard.json", "align.left_to_key_object.json", "distribute.horizontal_spacing_key_object.json", "align.vertical_center.json", "distribute.horizontal_center.json", "boolean.intersection.json", "boolean.subtract_front.json", "character.underline.json", "character.all_caps.json", "character.small_caps.json", "character.strikethrough.json", "character.leading.json", "character.kerning.json", "character.superscript.json", "character.subscript.json", "character.language.json", "character.anti_aliasing.json", "character.font_family.json", "character.style_name.json", "character.horizontal_scale.json", "stroke.join_miter.json", "stroke.cap_butt.json", "stroke.align_outside.json", "stroke.miter_limit.json", "properties.y.json", "properties.rotation.json", "paragraph.align_right.json", "object.group.json", "align.left.json", "character.tracking.json", "opacity.opacity.json", "paragraph.align_center.json", "paragraph.align_center_styled_wrap.json", "character.all_caps_styled_wrap.json", "character.superscript_styled_wrap.json", "character.stack_super_underline.json", "character.stack_rotation_shift.json", "properties.h.json", "stroke.align_inside.json", "stroke.join_round.json", "stroke.weight.json", "stroke.dashed.json", "stroke.dash_1.json", "stroke.gap_1.json", "stroke.dash_pair_2.json", "gradient.linear.json", "gradient.radial.json", "gradient.angle.json", "gradient.aspect_ratio.json", "gradient.method.json", "gradient.dither.json", "gradient.stop_opacity.json", "gradient.stop_location.json", "opacity.blend_mode.json", "align.horizontal_center.json", "boolean.union.json", "character.font_size.json", "color.hex.json", "properties.w.json", "properties.x.json", "stroke.cap_square.json", "selection.drag.json", "rect.draw.json", "ellipse.draw.json", "line.draw.json", "polygon.draw.json",
    // Row 284 admitted these two forms scripts (seed, panel_menu, the dialog
    // step, read: dialog); `scriptCorpus` replays them through `formsRun`.
    "artboard_options.fill_white.json", "artboard_options.preset_a4.json",
                                     "shortcut.delete.json", "shortcut.undo.json", "rounded_rect.draw.json", "star.draw.json", "pencil.draw.json", "rect.draw_shift.json", "partial_selection.marquee.json", "shortcut.redo.json", "ellipse.draw_shift.json", "selection.drag_alt.json", "magic_wand.click.json", "shortcut.nudge.json",
    // Rows 509, 512 and 521 (12-17): each expected is the read the web app and the Mac app gave,
    // byte for byte equal, at main 7bed2386d.
    "boolean.union_slanted_polygons.json", "boolean.make_and_expand_compound.json",
    "artboard.drag_carries_a_turned_layers_member.json",
    // Rows 523 and 524 (12-18): worked out from ARTBOARD_TOOL.md, by no port. Each was red here first.
    "artboard.drag_then_undo.json", "artboard.alt_drag_duplicates.json",
    "path_eraser.drag_then_undo.json",
    // Row 518 (12-18): gestures and keys that alternate. The first's expected is the read the web app and the Mac app
    // gave; the second's was theirs too, until its drag went to even units and its read was moved by hand to match.
    "rotate.turn_move_turn.json", "selection.drag_two_shapes_then_undo.json",
    // Row 532 (12-18): each expected is the read the web app gave BEFORE the fix for the same letters typed with no
    // Edit command (a b d; a b c and three Backspaces; the third is the first's with a b).
    "type.undo_while_typing.json", "type.cut_from_the_menu.json", "type.undo_from_the_menu.json",
    // Row 533 (12-18): the read the web app gave BEFORE the fix for a b c typed with no other command.
    "type.hide_then_undo_from_the_menu.json"]

/// The tool an input script names: the Type tools are native, with a clipboard
/// of the script's own so a test never writes the person's; every other one is a YAML tool.
private func scriptTool(_ id: String, in ws: WorkspaceData, pasteboard own: NSPasteboard) -> (any CanvasTool)? {
    switch id {
    case "type": let t = TypeTool(); t.pasteboard = own; return t
    case "type_on_path": let t = TypeOnPathTool(); t.pasteboard = own; return t
    default: return loadYamlTool(id, in: ws)
    }
}

/// One menu step, `{"menu": <item id>}`: the menubar item's action, run as the
/// live menu runs it (``MenuActions/run``, Rust `menu_native::run`). True when
/// the item exists and its action is one of the model-pure verbs; an item this
/// runner cannot run (a dialog, the clipboard) is refused, never skipped.
private func runScriptMenuStep(_ itemId: String, model: Model) -> Bool {
    func find(_ node: Any?) -> [String: Any]? {
        if let d = node as? [String: Any] {
            if d["id"] as? String == itemId { return d }
            for k in d.keys.sorted() { if let f = find(d[k]) { return f } }
        } else if let l = node as? [Any] {
            for v in l { if let f = find(v) { return f } }
        }
        return nil
    }
    guard let entry = find(WorkspaceData.load()?.menubar()),
          let action = entry["action"] as? String else { return false }
    // While text is being typed the item is the session's first, as in the live
    // menu (row 532).
    if MenuActions.runInTextSession(action, model: model) { return true }
    // The verbs whose YAML is `doc.op` run the declared action, as the live
    // menu (``JasCommands``) and the engine's menu door do.
    if MenuActions.yamlVerbs.contains(action) {
        LayersPanel.dispatchYamlAction(action, model: model)
        return true
    }
    return false
}

/// One panel step, `{"panel", "widget", "event", "value"?}`, run as the app
/// runs it: the panel opened the way the dock opens it (its `state:` defaults,
/// active), the scope the dock renders with (`panel`, `state`,
/// `active_document`), then ``PanelWidgetEvents``. True when the act ran.
/// `modifiers` reach a click (row 345: the forms runner's id route passes the
/// step's `shift`/`alt`/`ctrl`, as Rust's `replay_forms` sends them; it dropped
/// them, and refused nothing, until 2026-11-30).
private func runScriptPanelStep(_ st: [String: Any], model: Model, modifiers: [String: Any] = [:]) -> Bool {
    guard let panelId = st["panel"] as? String, let widgetId = st["widget"] as? String,
          let event = st["event"] as? String,
          let panel = WorkspaceData.load()?.panel(panelId),
          let widget = WidgetEvent.findWidget(in: panel["content"], id: widgetId) else { return false }
    // The scope is the one the dock renders and acts with
    // (`buildPanelBodyContext`): the stored panel state with the selection's
    // live values merged in, and the live `state` map. A `disabled` bind is
    // evaluated there, so a step the app refuses is refused here too
    // (`stk_miter_limit` at a bevel join).
    let ws = WorkspaceData.load()!
    let route = PanelWidgetEvents(model: model, panelId: panelId, scope: buildPanelBodyContext(
        ws: ws, model: model, contentId: panelId, opacityPanel: OpacityPanelState()))
    let result: WidgetEvent.Result
    switch event {
    case "click" where WidgetEvent.clickKinds.contains(widget["type"] as? String ?? ""):
        result = route.click(widget, modifiers: modifiers)
    case "click": result = route.press(widget)
    case "commit": result = route.commit(widget, text: st["value"] as? String)
    default: return false
    }
    return result.outcome == "committed"
}

/// The level-1 runner evaluates a widget's `disabled` in the scope the APP
/// renders the panel with: the stored panel state with the selection's live
/// values merged in. It used the stored state alone, whose `join` default is
/// "miter", so it applied a miter-limit commit at a bevel join that the live
/// app refuses (`stk_miter_limit` declares `disabled: panel.join != "miter"`).
@Test func aScriptPanelStepOnADisabledWidgetIsRefusedAsTheAppRefusesIt() {
    let model = runGestureModel(["name": "disabled", "setup_svg": "rect_with_stroke.svg", "tool": "selection",
                                 "app_state": [:] as [String: Any],
                                 "events": [["kind": "press", "x": 36, "y": 18], ["kind": "release", "x": 36, "y": 18]]])
    let commit: [String: Any] = ["panel": "stroke_panel_content", "widget": "stk_miter_limit",
                                 "event": "commit", "value": "4"]
    #expect(!runScriptPanelStep(commit, model: model), "a commit on a disabled widget ran")
    // Control: once the join is miter the same commit runs.
    #expect(runScriptPanelStep(["panel": "stroke_panel_content", "widget": "stk_join_miter", "event": "click"], model: model))
    #expect(runScriptPanelStep(commit, model: model), "the enabled commit did not run")
}

/// The token an expected file writes where the op MINTS an id (`boolean.divide`
/// gives each fragment of a split source a fresh one). At each `"id":"<minted>"`
/// the read-back must carry an 8-character base-36 id, pairwise distinct; every
/// other id is compared as bytes, and the counts of `"id":` must agree. Each
/// accepted id becomes the token. Rust's `accept_minted_ids` is the same law.
private let mintedToken = "<minted>"

/// The open's artboard, set aside exactly as Rust's engine replay
/// (`ffi_script_replay.rs`, `set_aside_the_opens_artboard`) and the Windows
/// level-2 oracle (`Compare-SbReadBack`) do: every expected file is built by
/// the codec, which adds no artboard, while a person's open adds the
/// at-least-one artboard with a fresh id. Only when the expected names no
/// artboards, and only exactly one, named `Artboard 1` with an 8-character
/// base-36 id; anything else in its place is refused by name.
private func setAsideTheOpensArtboard(_ got: String, _ want: String) -> Result<String, MintRefusal> {
    let head = "{\"artboards\":["
    if want.contains("\"artboards\":") || !got.hasPrefix(head) { return .success(got) }
    guard let end = got.range(of: "],") else {
        return .failure(MintRefusal("the read-back opens with an artboards member this reader cannot delimit"))
    }
    let member = String(got[got.index(got.startIndex, offsetBy: head.count - 1)...end.lowerBound])
    guard let abs = try? JSONSerialization.jsonObject(with: member.data(using: .utf8)!) as? [[String: Any]] else {
        return .failure(MintRefusal("the read-back opens with an artboards member this reader cannot delimit"))
    }
    guard abs.count == 1 else {
        return .failure(MintRefusal("the read-back carries \(abs.count) artboards where the expected names none; the open adds exactly one"))
    }
    let id = abs[0]["id"] as? String ?? ""
    let name = abs[0]["name"] as? String ?? ""
    let base36 = id.allSatisfy { ("0"..."9").contains($0) || ("a"..."z").contains($0) }
    guard id.count == 8, base36, name == "Artboard 1" else {
        return .failure(MintRefusal("an artboard the expected does not name, and not the one the open adds: id \"\(id)\" name \"\(name)\""))
    }
    return .success("{" + String(got[end.upperBound...]))
}

private func acceptMintedIds(_ got: String, _ want: String) -> Result<String, MintRefusal> {
    let key = "\"id\":\""
    guard want.contains(key + mintedToken + "\"") else { return .success(got) }
    func ids(_ s: String) -> [Range<String.Index>] {
        var out: [Range<String.Index>] = []
        var from = s.startIndex
        while let k = s.range(of: key, range: from..<s.endIndex) {
            let end = s[k.upperBound...].firstIndex(of: "\"") ?? k.upperBound
            out.append(k.upperBound..<end)
            from = end
        }
        return out
    }
    let g = ids(got), w = ids(want)
    guard g.count == w.count else {
        return .failure(MintRefusal("the read-back carries \(g.count) ids where the expected names \(w.count)"))
    }
    var out = "", seen = Set<Substring>(), at = got.startIndex
    for (gr, wr) in zip(g, w) where want[wr] == mintedToken {
        let id = got[gr]
        guard id.count == 8, id.allSatisfy({ ("0"..."9").contains($0) || ("a"..."z").contains($0) }) else {
            return .failure(MintRefusal("a minted id is not an 8-character base-36 id: \"\(id)\""))
        }
        guard seen.insert(id).inserted else {
            return .failure(MintRefusal("the minted id \"\(id)\" is carried twice; a mint is fresh"))
        }
        out += got[at..<gr.lowerBound] + mintedToken
        at = gr.upperBound
    }
    return .success(out + got[at...])
}

private struct MintRefusal: Error, Equatable {
    let why: String
    init(_ why: String) { self.why = why }
}

@Test func aMintedIdIsAcceptedOnlyWhereTheExpectedNamesOneAndOnlyFresh() {
    func el(_ id: String) -> String { "{\"id\":\"\(id)\",\"type\":\"polygon\"}" }
    func doc(_ a: String, _ b: String) -> String { "{\"layers\":[\(el(a)),\(el(b))]}" }
    func why(_ r: Result<String, MintRefusal>) -> String {
        if case .failure(let e) = r { return e.why } else { return "" }
    }
    let want = doc(mintedToken, mintedToken)
    #expect(acceptMintedIds(doc("l006y7om", "7xkxpudp"), want) == .success(want))
    // No token: the read-back is untouched, so its ids are compared as bytes.
    #expect(acceptMintedIds(doc("l006y7om", "7xkxpudp"), doc("aaaaaaaa", "bbbbbbbb"))
            == .success(doc("l006y7om", "7xkxpudp")))
    // A literal id beside a token is left for the byte comparison.
    let mixed = doc("keepthis", mintedToken)
    #expect(acceptMintedIds(doc("keepthis", "7xkxpudp"), mixed) == .success(mixed))
    #expect(acceptMintedIds(doc("changed1", "7xkxpudp"), mixed) != .success(mixed))
    // One id stamped twice, a wrong shape, a missing id: refused by name.
    #expect(why(acceptMintedIds(doc("l006y7om", "l006y7om"), want)).contains("carried twice"))
    #expect(why(acceptMintedIds(doc("L006Y7OM", "7xkxpudp"), want)).contains("not an 8-character"))
    #expect(why(acceptMintedIds(doc("l006y7o", "7xkxpudp"), want)).contains("not an 8-character"))
    let one = "{\"layers\":[\(el("l006y7om")),{\"type\":\"polygon\"}]}"
    #expect(why(acceptMintedIds(one, want)).contains("carries 1 ids where the expected names 2"))
}

/// Row 85's Swift half (G11 from the canvas): the replay delivers a
/// `{"kind": "double_click"}` pointer step to the active tool's
/// `onDoubleClick`, after the second press/release pair, as the browser's
/// `dblclick` comes (TESTING.md section 6). The selection tool's double-click
/// on a group enters isolation, so a click on the group's child then selects
/// the CHILD. The control is the same clicks with the double removed: they
/// select the group. The point is derived from the fixture's own line (its
/// midpoint, clear of the rect and the circle), never typed.
/// Swift lands this first while cargo is frozen (O54); Rust's
/// `ffi_script_replay` conforms to the same grammar, not to this runner.
@Test func doubleClickStepEntersIsolationThenAClickSelectsTheChild() throws {
    let probe = svgToDocument(readFixture("svg/complex_document.svg"))
    guard case .group(let g) = probe.getElement([0, 2]), case .line(let ln) = g.children[0] else {
        Issue.record("complex_document.svg no longer has a group holding a line at [0, 2]")
        return
    }
    let x = (ln.x1 + ln.x2) / 2, y = (ln.y1 + ln.y2) / 2
    func click() -> [[String: Any]] {
        [["kind": "press", "x": x, "y": y], ["kind": "release", "x": x, "y": y]]
    }
    func run(_ events: [[String: Any]]) -> Model {
        runGestureModel(["name": "g11.double_click", "setup_svg": "complex_document.svg",
                         "tool": "selection", "app_state": [:], "events": events])
    }
    let withDouble = run(click() + click() + [["kind": "double_click", "x": x, "y": y]] + click())
    #expect(withDouble.layersIsolationStack == [[0, 2]])
    #expect(withDouble.document.selection.map(\.path) == [[0, 2, 0]])
    let control = run(click() + click() + click())
    #expect(control.layersIsolationStack == [])
    #expect(control.document.selection.map(\.path) == [[0, 2]])
}

/// Row 293: the name list IS the shipped corpus, so a script admitted later
/// cannot be skipped by this port's whole-corpus runner without a red (Rust
/// replays the directory by glob; this port by name).
@Test func scriptFixturesIsTheShippedCorpus() throws {
    let dir = (fixturesPath() as NSString).appendingPathComponent("input_scripts")
    let onDisk = try FileManager.default.contentsOfDirectory(atPath: dir)
        .filter { $0.hasSuffix(".json") && !$0.hasSuffix(".expected.json") }.sorted()
    #expect(onDisk.count > 100, "the corpus was found (\(onDisk.count))")
    #expect(scriptFixtures.sorted() == onDisk,
            "not in scriptFixtures: \(Set(onDisk).subtracting(scriptFixtures).sorted()); not on disk: \(Set(scriptFixtures).subtracting(onDisk).sorted())")
}

/// Whether a script uses a section-6 form the gesture route does not take: a
/// panel_menu or dialog step, a read before its last step, or a non-empty
/// `app_state` seed. Mirrors Rust `uses_forms` (row 284); `formsRun` delivers
/// them (row 275).
private func scriptUsesForms(_ script: [String: Any]) -> Bool {
    let steps = (script["steps"] as? [[String: Any]]) ?? []
    let earlyRead = steps.dropLast().contains { $0["read"] != nil }
    let seeded = !(((script["app_state"] as? [String: Any]) ?? [:]).isEmpty)
    return steps.contains { $0["panel_menu"] != nil || $0["dialog"] != nil } || earlyRead || seeded
}

@Test func scriptCorpus() throws {
    #expect(!scriptFixtures.isEmpty)
    for fixture in scriptFixtures {
        let script = try JSONSerialization.jsonObject(
            with: readFixture("input_scripts/\(fixture)").data(using: .utf8)!) as! [String: Any]
        let item = script["item"] as! String
        // Row 293: a forms script replays through `formsRun`; its LAST document
        // read is the read-back, after its expected_dialog is checked, as Rust's
        // corpus runner does (`corpus_read_back`).
        if scriptUsesForms(script) {
            let out = formsRun(script)
            if let why = formsRefusal(out) { Issue.record("script \(item): \(why)"); continue }
            if let want = script["expected_dialog"] as? [Any] {
                let w = want.map { ($0 as? String) ?? "null" }
                if w != formsDialogReads(out) {
                    Issue.record("script \(item): the dialog reads \(formsDialogReads(out)) are not expected_dialog \(w)")
                    continue
                }
            }
            let expected = readFixture("input_scripts/\(script["expected_json"] as! String)")
                .trimmingCharacters(in: .whitespacesAndNewlines)
            // The open's artboard and minted ids, as the gesture branch below
            // and Rust's engine replay (`set_aside_the_opens_artboard`,
            // `accept_minted_ids`, for EVERY script) treat them. Until 12-17
            // this branch compared the raw read, which only a forms script
            // whose expected names its artboards could pass.
            guard let raw = formsDocReads(out).last else {
                Issue.record("script \(item): the forms run made no document read")
                continue
            }
            let actual: String
            switch setAsideTheOpensArtboard(raw, expected).flatMap({ acceptMintedIds($0, expected) }) {
            case .success(let a): actual = a
            case .failure(let e):
                Issue.record("script \(item): \(e.why)")
                continue
            }
            #expect(actual == expected, "script \(item): the forms read-back moved")
            continue
        }
        let steps = script["steps"] as! [[String: Any]]
        guard let last = steps.last, last.count == 1, last["read"] as? String == "document" else {
            Issue.record("script \(item): must end on a document read")
            continue
        }
        var events: [[String: Any]] = []
        // PANEL and MENU steps run through the app's widget-event route
        // (`PanelWidgetEvents`) and the menubar's, at their place in the
        // script: the gesture runner hands each back to `scriptStep` below.
        for (i, st) in steps.dropLast().enumerated() {
            if st["panel"] != nil || st["menu"] != nil {
                events.append(["kind": "script_step", "index": i, "step": st])
            } else if let kind = st["kind"] as? String, ["press", "move", "release", "double_click"].contains(kind) {
                events.append(st)
            } else if st["kind"] == nil, let key = st["key"] as? String {
                // A KEY step (the key corpus's chord form). Mirrors Rust
                // `script_as_gesture_case`; the engine takes no `meta`.
                if corpusFlag(st["meta"]) {
                    Issue.record("script \(item): step \(i) carries meta, which the engine's key route does not take")
                    continue
                }
                var ev: [String: Any] = ["kind": "key", "key": key]
                for m in ["ctrl", "shift", "alt"] { if let v = st[m] { ev[m] = v } }
                events.append(ev)
            } else {
                Issue.record("script \(item): step \(i) is not replayable at level 1 yet (pointer and key steps only)")
            }
        }
        let tc: [String: Any] = ["name": item, "setup_svg": script["setup_svg"]!, "tool": script["tool"]!,
                                 "app_state": script["app_state"] ?? [:], "paint": try freshPaint(), "events": events]
        let expected = readFixture("input_scripts/\(script["expected_json"] as! String)")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let model = runGestureModel(tc, opening: true) { ev, model in
            let i = ev["index"] as! Int
            let st = ev["step"] as! [String: Any]
            if let menuId = st["menu"] as? String {
                if !runScriptMenuStep(menuId, model: model) {
                    Issue.record("script \(item): step \(i) \(st): the menu item did not run")
                }
            } else if !runScriptPanelStep(st, model: model) {
                Issue.record("script \(item): step \(i) \(st): the panel act did not run")
            }
        }
        let actual: String
        let readBack: String
        switch setAsideTheOpensArtboard(documentToTestJson(model.document), expected) {
        case .success(let r): readBack = r
        case .failure(let e):
            Issue.record("script \(item): \(e.why)")
            continue
        }
        switch acceptMintedIds(readBack, expected) {
        case .success(let a): actual = a
        case .failure(let e):
            Issue.record("script \(item): \(e.why)")
            continue
        }
        #expect(actual == expected, "script \(item): the level-1 read-back differs from the expected")
    }
}

// ===============================================================
// THE CIRCLE INVARIANT — a Shift-constrained draw is SQUARE
// BIT-EXACTLY, at any zoom and any pan.
//
//     ellipse.rx == ellipse.ry        rect.width == rect.height
//
// Built as a CHECKER with a GENERATIVE lane rather than as more gesture
// vectors, because vectors are the wrong instrument here. DYADICSIDE
// fixed the cause (the constrained side is CARRIED in `doc_w`/`doc_h`,
// never RECOVERED by re-subtracting the anchor) but pinned it with two
// hand-picked drags, and the round trip `(anchor + side) - anchor` only
// loses an ulp when the sum crosses a binade — so most candidate vectors
// are exact BY LUCK and the original defect needed a SEARCHED-FOR vector
// to show itself.
//
// Three lanes, in the ruled order — the checker is the law, the corpus
// is its witnesses, the generative lane is its growing confidence:
//
//   `checkShiftConstrain`        the predicate (the law)
//   `shiftConstrainWitnesses`    the named corpus, deterministic
//   `shiftConstrainGenerative`   fresh vectors, fresh seed each run
//
// All three read test_fixtures/properties/shift_constrain_square.json,
// whose `_doc` carries the full rationale. Mirrors Rust
// `check_shift_constrain` / `shift_constrain_witnesses` /
// `shift_constrain_generative` (jas_dioxus/src/cross_language_test.rs).
// ---------------------------------------------------------------

/// One Shift-constrained draw, in the terms the checker takes: the view it
/// happens on and the two viewport points that bracket it. Mirrors Rust
/// `ShiftDraw`.
private struct ShiftDraw {
    var zoom: Double
    var offsetX: Double
    var offsetY: Double
    var pressX: Double
    var pressY: Double
    var releaseX: Double
    var releaseY: Double

    /// The gesture case this draw denotes: press, one dragging move with Shift
    /// held, release at the same point with Shift held. Shaped for
    /// `runGestureModel`, so the checker drives the PRODUCTION CanvasTool seam
    /// through the same replay path the gesture corpus uses — not a private
    /// re-derivation of what the tool would have done.
    func gestureCase(tool: String, setupSvg: String, viewport: (Double, Double)) -> [String: Any] {
        [
            "name": "shift_constrain/\(tool)",
            "setup_svg": setupSvg,
            "tool": tool,
            "view": [
                "zoom_level": zoom,
                "view_offset_x": offsetX,
                "view_offset_y": offsetY,
                "viewport_w": viewport.0,
                "viewport_h": viewport.1,
            ] as [String: Any],
            "events": [
                ["kind": "press", "x": pressX, "y": pressY] as [String: Any],
                ["kind": "move", "x": releaseX, "y": releaseY,
                 "dragging": true, "shift": true] as [String: Any],
                ["kind": "release", "x": releaseX, "y": releaseY,
                 "shift": true] as [String: Any],
            ],
        ]
    }
}

/// THE CHECKER. Replay `draw` with `tool` and rule the committed element
/// legal: it must EXIST at `path`, and its two named fields must be the SAME
/// Double.
///
/// Returns `nil` when legal, a complaint when not — a predicate rather than an
/// assertion, so the generative lane can collect several failures and report
/// the shape of them instead of aborting on the first.
///
/// The equality is `==`, with no tolerance band, deliberately. A circle is a
/// circle only if the radii are the same Double: the model types the shape by
/// comparing them and the 4-decimal-place canonical golden cannot see a 1e-14
/// gap, so an "almost equal" pair is exactly the defect this exists to catch.
///
/// Mirrors Rust `check_shift_constrain`.
private func checkShiftConstrain(
    _ draw: ShiftDraw,
    tool: String,
    fields: (String, String),
    setupSvg: String,
    path: [Int],
    viewport: (Double, Double)
) -> String? {
    let tc = draw.gestureCase(tool: tool, setupSvg: setupSvg, viewport: viewport)
    let doc = runGestureModel(tc).document
    guard let el = doc.tryGetElement(path) else {
        return """
            \(tool): nothing was committed at path \(path) — the 1-pixel commit \
            guard suppressed the draw, so this case asserts nothing
            """
    }
    // `gestureExactField` returns nil for a field it does not carry — the same
    // explicit table the `expected_exact` channel reads, so a fixture naming an
    // unreadable field fails loudly instead of asserting nothing.
    guard let a = gestureExactField(el, fields.0), let b = gestureExactField(el, fields.1) else {
        return "\(tool): fields \(fields.0)/\(fields.1) are not readable on this element kind"
    }
    if a == b { return nil }
    return """
        \(tool): \(fields.0) = \(a) but \(fields.1) = \(b) (delta \(b - a)) — a \
        Shift-constrained draw must be square BIT-EXACTLY; view zoom=\(draw.zoom) \
        offset=(\(draw.offsetX), \(draw.offsetY)), press=(\(draw.pressX), \(draw.pressY)), \
        release=(\(draw.releaseX), \(draw.releaseY))
        """
}

/// THE MUTANT — the PRE-DYADICSIDE spelling, kept so the checker's teeth can be
/// measured rather than assumed.
///
/// This is NOT a second copy of the implementation; it is the BUG, written
/// down. Before DYADICSIDE the commit recovered the half-side as
/// `abs(doc_end - doc_start) / 2`, re-subtracting the anchor that had just been
/// added to it, and that round trip is not exact away from a dyadic zoom.
/// Returns the pair (x half-side, y half-side) the old spelling would have
/// committed; they differ exactly on the vectors that spelling gets wrong.
///
/// Used two ways: every witness asserts that the mutant's verdict matches its
/// recorded `discriminating` flag, and the generative lane refuses a run in
/// which too few of its fresh vectors could have caught the bug. A checker that
/// cannot fail the bug it was written for is worth zero, so that is measured
/// continuously.
///
/// IF THE TOOLS' CONSTRAINT ARITHMETIC EVER CHANGES SHAPE, this must be
/// re-derived or deleted outright — a stale mutant measures nothing while
/// looking like it measures something. Spelled to match the YAML step for step,
/// including `0.0 - side` for the negative branch (the expression language's
/// `0 - max(...)`). Mirrors Rust `dyadicside_mutant`.
private func dyadicsideMutant(_ draw: ShiftDraw) -> (Double, Double) {
    // doc = (screen - view_offset) / zoom — YamlTool's pointerEventPayload.
    let docStartX = (draw.pressX - draw.offsetX) / draw.zoom
    let docStartY = (draw.pressY - draw.offsetY) / draw.zoom
    let docX = (draw.releaseX - draw.offsetX) / draw.zoom
    let docY = (draw.releaseY - draw.offsetY) / draw.zoom
    let side = max(abs(docX - docStartX), abs(docY - docStartY))
    let docEndX = docStartX + (docX >= docStartX ? side : 0.0 - side)
    let docEndY = docStartY + (docY >= docStartY ? side : 0.0 - side)
    return (abs(docEndX - docStartX) / 2.0, abs(docEndY - docStartY) / 2.0)
}

/// Would the pre-DYADICSIDE spelling get this vector WRONG?
private func mutantIsDiscriminating(_ draw: ShiftDraw) -> Bool {
    let (a, b) = dyadicsideMutant(draw)
    return a != b
}

/// The shared property fixture, parsed once per test.
private func shiftConstrainFixture() -> [String: Any] {
    let data = readFixture("properties/shift_constrain_square.json").data(using: .utf8)!
    guard let fx = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
        fatalError("properties/shift_constrain_square.json is not valid JSON")
    }
    return fx
}

/// `(tool id, (field a, field b))` pairs the fixture declares.
private func shiftConstrainTools(_ fx: [String: Any]) -> [(String, (String, String))] {
    (fx["tools"] as! [[String: Any]]).map { t in
        let fields = t["fields"] as! [String]
        precondition(fields.count == 2, "a tool's `fields` names exactly the pair that must be equal")
        return (t["tool"] as! String, (fields[0], fields[1]))
    }
}

/// The fixture's setup / path / viewport, shared by both lanes.
private func shiftConstrainEnv(_ fx: [String: Any]) -> (String, [Int], (Double, Double)) {
    let setup = fx["setup_svg"] as! String
    let path = (fx["element_path"] as! [NSNumber]).map { $0.intValue }
    let viewport = (
        corpusNumber(fx["viewport_w"])!,
        corpusNumber(fx["viewport_h"])!
    )
    return (setup, path, viewport)
}

/// LANE 2 — THE WITNESSES. Every named vector, against every tool,
/// deterministically, every run.
///
/// Also asserts each witness's recorded `discriminating` flag against the
/// mutant, so the corpus proves its own teeth: nine of the eleven vectors here
/// would have caught the DYADICSIDE bug, and this test says so out loud every
/// run rather than trusting a comment written the day they were searched for.
@Test func shiftConstrainWitnesses() {
    let fx = shiftConstrainFixture()
    let (setup, path, viewport) = shiftConstrainEnv(fx)
    let tools = shiftConstrainTools(fx)
    let witnesses = fx["witnesses"] as! [[String: Any]]
    #expect(!witnesses.isEmpty, "the witness corpus must not be empty")

    var discriminating = 0
    var failures: [String] = []

    for w in witnesses {
        let name = w["name"] as! String
        let press = (w["press"] as! [NSNumber]).map { $0.doubleValue }
        let release = (w["release"] as! [NSNumber]).map { $0.doubleValue }
        let draw = ShiftDraw(
            zoom: corpusNumber(w["zoom"])!,
            offsetX: corpusNumber(w["view_offset_x"])!,
            offsetY: corpusNumber(w["view_offset_y"])!,
            pressX: press[0], pressY: press[1],
            releaseX: release[0], releaseY: release[1])

        // The witness's claim about its own power, checked.
        guard let claimed = corpusBool(w["discriminating"]) else {
            Issue.record("witness '\(name)' must record `discriminating`")
            continue
        }
        let actual = mutantIsDiscriminating(draw)
        #expect(
            actual == claimed,
            """
            witness '\(name)' records discriminating=\(claimed), but the \
            pre-DYADICSIDE mutant says \(actual) (mutant halves \(dyadicsideMutant(draw))). \
            Either the flag is stale or the mutant no longer models the old spelling.
            """)
        if actual { discriminating += 1 }

        for (tool, fields) in tools {
            if let why = checkShiftConstrain(
                draw, tool: tool, fields: fields, setupSvg: setup, path: path, viewport: viewport)
            {
                failures.append("witness '\(name)': \(why)")
            }
        }
    }

    #expect(
        discriminating >= 2,
        """
        the witness corpus has lost its teeth: only \(discriminating) of \
        \(witnesses.count) vectors would catch the pre-DYADICSIDE spelling
        """)
    #expect(
        failures.isEmpty,
        """
        the circle invariant failed on \(failures.count) witness/tool pair(s):
          \(failures.joined(separator: "\n  "))
        """)
}

// ---------------------------------------------------------------
// The seeded input stream. Spelled identically in Rust
// (`PropertyStream` / `property_seed` / `shift_draw_sample`) so a seed
// that goes red in one port replays vector-for-vector in the other —
// pinned by `stream_pin` in the fixture.
// ---------------------------------------------------------------

/// The house LCG (Numerical Recipes constants, as in `ShapeRecognizeTests` and
/// `FirstRepeatedVertexTests`), on a SplitMix64-finalized seed.
///
/// The finalizer matters: raw LCG states for adjacent seeds differ by only the
/// multiplier, so `JAS_PROPERTY_SEED=1` and `=2` would otherwise produce
/// near-identical first draws — a trap for anyone replaying by hand.
private struct PropertyStream {
    private var state: UInt64

    init(seed: UInt64) {
        var z = seed
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        state = z ^ (z >> 31)
    }

    /// Next draw, uniform in [0, 1).
    mutating func u() -> Double {
        state = state &* 1664525 &+ 1013904223
        return Double(state >> 11) / Double(UInt64(1) << 53)
    }
}

private func lerp(_ lo: Double, _ hi: Double, _ u: Double) -> Double {
    lo + (hi - lo) * u
}

/// A signed magnitude in [lo, hi] from ONE draw: the low half of the unit
/// interval is the negative branch, the high half the positive one, each
/// rescaled back to [0, 1). Both rescalings are exact in binary (Sterbenz on
/// `u - 0.5`, and a multiply by 2), so the two ports cannot disagree about them.
private func signedMagnitude(_ u: Double, _ lo: Double, _ hi: Double) -> Double {
    if u < 0.5 {
        return -(lo + (hi - lo) * (u * 2.0))
    }
    return lo + (hi - lo) * ((u - 0.5) * 2.0)
}

/// Draw ONE Shift-constrained draw from the stream. Nine values, in the order
/// the fixture's `_generative_doc` records; both ports must consume them in that
/// order or the streams diverge.
///
/// The drag is an OFFSET from the press, not an independent second point, so
/// `drag_min` guarantees the 1-pixel commit guard is cleared and no rejection
/// sampling is needed — every draw is a real case. Mirrors Rust
/// `shift_draw_sample`.
private func shiftDrawSample(_ st: inout PropertyStream, _ cfg: [String: Any]) -> ShiftDraw {
    func n(_ k: String) -> Double {
        // A number, never a bool, as Rust's `as_f64()` reads (row 251).
        guard let v = corpusNumber(cfg[k]) else { fatalError("generative.\(k) must be a number") }
        return v
    }
    let zoom = lerp(n("zoom_min"), n("zoom_max"), st.u())
    let offsetX = lerp(n("offset_min"), n("offset_max"), st.u())
    let offsetY = lerp(n("offset_min"), n("offset_max"), st.u())
    var pressX = lerp(n("press_min"), n("press_max"), st.u())
    var pressY = lerp(n("press_min"), n("press_max"), st.u())
    var dx = signedMagnitude(st.u(), n("drag_min"), n("drag_max"))
    var dy = signedMagnitude(st.u(), n("drag_min"), n("drag_max"))

    // Axis lock: a pure horizontal or vertical Shift drag takes the other branch
    // (the zero axis has no sign to follow, so it takes the positive one). A
    // continuous generator produces an exact zero with probability zero, so it
    // has to be asked for. At most one axis is zeroed — both would fail the
    // commit guard.
    let axis = st.u()
    let p = n("axis_zero_p")
    if axis < p {
        dy = 0.0
    } else if axis < 2.0 * p {
        dx = 0.0
    }

    var releaseX = pressX + dx
    var releaseY = pressY + dy

    // Quantize lock: real pointer events are usually integral, and integral
    // screen coordinates are a measurably different population (at zoom 0.1, 1/3
    // and 1.0 they are exact under the old spelling where continuous ones are
    // not). Rounding shaves at most 1 px off the drag, and drag_min is 3, so the
    // commit guard still holds.
    if st.u() < n("quantize_p") {
        pressX = pressX.rounded()
        pressY = pressY.rounded()
        releaseX = releaseX.rounded()
        releaseY = releaseY.rounded()
    }

    return ShiftDraw(
        zoom: zoom, offsetX: offsetX, offsetY: offsetY,
        pressX: pressX, pressY: pressY, releaseX: releaseX, releaseY: releaseY)
}

/// The seed for this run: `JAS_PROPERTY_SEED` if the environment names one,
/// otherwise the nanosecond clock. FRESH EVERY RUN is the point — the lane
/// exists to see vectors nobody chose. Mirrors Rust `property_seed`.
private func propertySeed() -> UInt64 {
    if let s = ProcessInfo.processInfo.environment["JAS_PROPERTY_SEED"] {
        guard let v = UInt64(s.trimmingCharacters(in: .whitespaces)) else {
            fatalError("JAS_PROPERTY_SEED=\(s) is not a UInt64")
        }
        return v
    }
    return DispatchTime.now().uptimeNanoseconds
        &+ UInt64(Date().timeIntervalSince1970 * 1_000_000_000) % 1_000_000_007
}

/// One pinned double, read as an IEEE-754 bit pattern in hex.
///
/// NOT a decimal literal, and the reason is measured: serde_json 1.0.149 with
/// default features (what jas_dioxus builds today) mis-parses 21397 of 199903
/// SHORTEST-ROUND-TRIP f64 literals by exactly 1 ulp — 10.7%. Swift's
/// JSONSerialization reads the same literals correctly, so the error is
/// one-sided and INVISIBLE FROM THIS ARM: a decimal pin would look perfect here
/// while the Rust arm silently fuzzed a different space. See the fixture's
/// `_stream_pin_doc`. Mirrors Rust `pinned_f64`.
private func pinnedF64(_ v: Any?) -> Double {
    guard let s = v as? String else {
        fatalError("stream_pin values are hex bit-pattern strings, got \(String(describing: v))")
    }
    let hex = s.hasPrefix("0x") ? String(s.dropFirst(2)) : s
    guard let bits = UInt64(hex, radix: 16) else {
        fatalError("stream_pin value \(s) is not hex")
    }
    return Double(bitPattern: bits)
}

/// Both ports draw the same vectors from the same seed. Compares the first few
/// cases of a FIXED seed against bit-pattern pins, `==` on doubles. Mirrors Rust
/// `assert_stream_pin`.
private func assertStreamPin(_ fx: [String: Any]) {
    let pin = fx["stream_pin"] as! [String: Any]
    // An integer, never a bool or a float, as Rust's `as_u64()` reads (row 251).
    guard let seedInt = corpusInt(pin["seed"]), seedInt >= 0 else { fatalError("stream_pin.seed must be a non-negative integer") }
    let seed = UInt64(seedInt)
    let cfg = fx["generative"] as! [String: Any]
    var st = PropertyStream(seed: seed)
    for (i, want) in (pin["cases"] as! [[String: Any]]).enumerated() {
        let got = shiftDrawSample(&st, cfg)
        let press = want["press"] as! [Any]
        let release = want["release"] as! [Any]
        let expect: [(String, Double, Double)] = [
            ("zoom", got.zoom, pinnedF64(want["zoom"])),
            ("view_offset_x", got.offsetX, pinnedF64(want["view_offset_x"])),
            ("view_offset_y", got.offsetY, pinnedF64(want["view_offset_y"])),
            ("press_x", got.pressX, pinnedF64(press[0])),
            ("press_y", got.pressY, pinnedF64(press[1])),
            ("release_x", got.releaseX, pinnedF64(release[0])),
            ("release_y", got.releaseY, pinnedF64(release[1])),
        ]
        for (field, g, w) in expect {
            #expect(
                g == w,
                """
                stream_pin seed \(seed) case \(i): \(field) is \(g) \
                (bits \(String(g.bitPattern, radix: 16))), expected EXACTLY \(w) \
                (bits \(String(w.bitPattern, radix: 16))). The two ports are no longer \
                fuzzing the same space, so every seed exchanged between them is meaningless.
                """)
        }
    }
}

/// LANE 3 — THE GENERATIVE LANE. The same checker, on vectors nobody chose,
/// from a fresh seed every run.
///
/// Three things are asserted, and the second and third are what keep the lane
/// from rotting into a no-op:
///
///   * every generated vector satisfies the circle invariant;
///   * every generated vector actually COMMITTED an element (the count is
///     checked against `cases`), so the guard can never quietly swallow the
///     population;
///   * at least `min_discriminating` of them are vectors the pre-DYADICSIDE
///     spelling would get WRONG, measured live by the mutant — the lane's teeth,
///     checked rather than assumed.
///
/// A failure prints the seed. `JAS_PROPERTY_SEED=<that seed>` replays the run
/// exactly, here or in Rust.
@Test func shiftConstrainGenerative() {
    let fx = shiftConstrainFixture()
    let (setup, path, viewport) = shiftConstrainEnv(fx)
    let tools = shiftConstrainTools(fx)
    let cfg = fx["generative"] as! [String: Any]
    let cases = corpusInt(cfg["cases"])!
    let minDiscriminating = corpusInt(cfg["min_discriminating"])!

    // The cross-language pin: both ports must draw the SAME vectors from the
    // same seed, or a seed reported by one is meaningless in the other.
    assertStreamPin(fx)

    let seed = propertySeed()
    print("""
        shiftConstrainGenerative: seed \(seed) (\(cases) cases x \(tools.count) tools) — \
        replay with JAS_PROPERTY_SEED=\(seed)
        """)

    var st = PropertyStream(seed: seed)
    var discriminating = 0
    var committed = 0
    var failures: [String] = []

    for i in 0..<cases {
        let draw = shiftDrawSample(&st, cfg)
        if mutantIsDiscriminating(draw) { discriminating += 1 }
        for (tool, fields) in tools {
            if let why = checkShiftConstrain(
                draw, tool: tool, fields: fields, setupSvg: setup, path: path, viewport: viewport)
            {
                // Cap the report: the first handful shows the shape, and the
                // seed reproduces the rest.
                if failures.count < 8 { failures.append("case \(i): \(why)") }
            } else {
                committed += 1
            }
        }
    }

    #expect(
        failures.isEmpty,
        """
        seed \(seed): the circle invariant failed on generated vectors (showing up to 8):
          \(failures.joined(separator: "\n  "))
        Replay with JAS_PROPERTY_SEED=\(seed)
        """)
    if failures.isEmpty {
        // Meaningful only when nothing failed, so every check committed.
        #expect(
            committed == cases * tools.count,
            """
            seed \(seed): only \(committed) of \(cases * tools.count) generated draws \
            committed an element — the generator has drifted below the 1-pixel commit \
            guard and is asserting nothing
            """)
    }
    #expect(
        discriminating >= minDiscriminating,
        """
        seed \(seed): only \(discriminating) of \(cases) generated vectors would catch the \
        pre-DYADICSIDE spelling (floor \(minDiscriminating)). The generator has been \
        narrowed or broken; a lane that cannot fail the bug it was written for is worth zero.
        """)
    // Report the teeth on the SUCCESS path too. A floor that is only read when
    // it trips hides a slow slide toward it; this number is the one to watch if
    // the generator is ever retuned.
    print("""
        shiftConstrainGenerative: \(discriminating)/\(cases) generated vectors discriminate \
        the pre-DYADICSIDE spelling (floor \(minDiscriminating))
        """)
}

// ===============================================================
// ALT-COPY drag gesture: ONE undo step. The Selection tool's
// alt-drag-copy lays a `copy_selection` op mid-gesture, and its post-copy
// moves once landed as a SEPARATE undo step. The whole
// select->drag->alt->move->release gesture must be exactly ONE: one undo restores the
// pre-gesture document (original in place, copy gone). Drives the
// production CanvasTool seam via `runGestureModel`, then asserts undo on
// the Model. Mirrors Rust `gesture_alt_mid_drag_copy_is_one_undo_step`
// (PATH B) and `gesture_alt_at_press_copy_is_one_undo_step` (PATH A).
// ---------------------------------------------------------------

/// Dump the journal (head + per-txn name/verbs) for diagnosis.
private func dumpJournal(_ label: String, _ model: Model) {
    print("--- \(label): journalHead=\(model.journalHeadValue) len=\(model.journal.count) canUndo=\(model.canUndo)")
    for (i, t) in model.journal.enumerated() {
        let ops = t.ops.map { o -> String in
            let dx = (o.params["dx"] as? NSNumber).map { "@dx=\($0.doubleValue)" } ?? ""
            return "\(o.op)\(o.targets)\(dx)"
        }
        print("    [\(i)] name=\(t.name ?? "nil") ops=\(ops)")
    }
}

/// Oracle for the alt-copy undo tests: the document the gesture must undo
/// back to — rect[0,0] selected, both originals in place, NO copy. Captured
/// by driving ONLY the selecting press (which selects but commits nothing),
/// so it includes the post-select selection that the first-move snapshot
/// captured. Mirrors Rust `before_drag_oracle`.
private func beforeDragOracle() -> String {
    documentToTestJson(runGestureModel([
        "setup_svg": "two_rects.svg",
        "tool": "selection",
        "events": [["kind": "press", "x": 36, "y": 36]],
    ]).document)
}

/// PATH B — Alt pressed MID-drag (the user's exact gesture): drag the
/// original, then hold Option, then keep dragging the copy, then release.
/// Must collapse to ONE undo step. This is the end-to-end proof the MOVE
/// seam now carries `alt` (so selection.yaml's mid-drag copy branch fires)
/// AND that the moves the preview restore undid leave the record, so the
/// gesture is the copy alone, one undo step. Mirrors Rust
/// `gesture_alt_mid_drag_copy_is_one_undo_step`.
@Test func gestureAltMidDragCopyIsOneUndoStep() {
    // two_rects.svg: rect[0] spans doc 0..72; press (36,36) hits its center.
    let beforeDrag = beforeDragOracle()

    let tc: [String: Any] = [
        "setup_svg": "two_rects.svg",
        "tool": "selection",
        "events": [
            ["kind": "press",   "x": 36, "y": 36],
            ["kind": "move",    "x": 50, "y": 36, "dragging": true],
            ["kind": "move",    "x": 60, "y": 36, "dragging": true],
            ["kind": "move",    "x": 60, "y": 36, "dragging": true, "alt": true],
            ["kind": "move",    "x": 80, "y": 36, "dragging": true, "alt": true],
            ["kind": "release", "x": 80, "y": 36, "alt": true],
        ],
    ]

    let model = runGestureModel(tc)
    dumpJournal("PATH B after gesture", model)

    let after = documentToTestJson(model.document)
    #expect(after != beforeDrag, "the alt-drag must have produced a copy")
    #expect(model.canUndo, "the gesture committed an undoable transaction")
    #expect(model.journalHeadValue == 1,
        "select->drag->alt->move->release must be exactly ONE undo step")
    #expect(model.journal.last?.ops.last?.op == "copy_selection",
        "the single undo step is the copy")

    model.undo()
    dumpJournal("PATH B after 1 undo", model)
    #expect(documentToTestJson(model.document) == beforeDrag,
        "one undo must restore the original and remove the copy")
    #expect(!model.canUndo,
        "after one undo the journal cursor is back at the origin (lock-step)")
    #expect(model.journalHeadValue == 0, "cursor back at origin")
}

/// PATH A — Alt held AT press (drag-to-duplicate from the start). Mirrors
/// Rust `gesture_alt_at_press_copy_is_one_undo_step`.
@Test func gestureAltAtPressCopyIsOneUndoStep() {
    let beforeDrag = beforeDragOracle()

    let tc: [String: Any] = [
        "setup_svg": "two_rects.svg",
        "tool": "selection",
        "events": [
            ["kind": "press",   "x": 36, "y": 36, "alt": true],
            ["kind": "move",    "x": 50, "y": 36, "dragging": true, "alt": true],
            ["kind": "move",    "x": 60, "y": 36, "dragging": true, "alt": true],
            ["kind": "move",    "x": 80, "y": 36, "dragging": true, "alt": true],
            ["kind": "release", "x": 80, "y": 36, "alt": true],
        ],
    ]

    let model = runGestureModel(tc)
    dumpJournal("PATH A after gesture", model)

    let after = documentToTestJson(model.document)
    #expect(after != beforeDrag, "the alt-drag must have produced a copy")
    #expect(model.canUndo, "the gesture committed an undoable transaction")
    #expect(model.journalHeadValue == 1,
        "alt-at-press drag-to-duplicate must be exactly ONE undo step")
    #expect(model.journal.last?.ops.last?.op == "copy_selection",
        "the single undo step is the copy")

    model.undo()
    dumpJournal("PATH A after 1 undo", model)
    #expect(documentToTestJson(model.document) == beforeDrag,
        "one undo must restore the original and remove the copy")
    #expect(!model.canUndo, "lock-step: cursor back at origin")
}

// MARK: - Action equivalence corpus (CROSS_LANGUAGE_TESTING.md §3b)
//
// Sibling to the GESTURE corpus above and the OPERATION corpus. Where the
// gesture corpus drives the CanvasTool seam (press / move / release) and the
// operation corpus drives opApply, this corpus drives the ACTION seam: the
// panel/menu/dialog `action` verbs the UI dispatches, which RESOLVE to
// ops/effects.
//
// Production seam: `LayersPanel.dispatchYamlAction(action, model:, params:)`
// (Sources/Panels/LayersPanel.swift) — the generic action dispatcher the live
// UI menu invokes for the layers-panel verbs (it is what
// `LayersPanel.dispatch("toggle_all_layers_visibility", …)` routes to). It
// loads the action's `effects` from the bundle, builds the `active_document`
// eval context (the `top_level_layers` / `top_level_layer_paths` rollups the
// effects read), and runs the effects through the SHARED `runEffects` pipeline,
// threading the action verb as the transaction name (OP_LOG.md §9). We drive
// THAT path, not a test-only shortcut, so passing here proves the real
// production route — the Swift analogue of Rust's generic `dispatch_action`.
//
// Fixture format (test_fixtures/actions/<name>.json) — a JSON array of cases,
// each:
//   {
//     "name":        "<case id>",
//     "setup_svg":   "<file under test_fixtures/svg/>",
//     "actions":     [ {"action": "<action_id>", "params": { <literals> }}, … ],
//     "expected_json": "<file under test_fixtures/actions/>"
//   }
// Each entry in `actions` is dispatched in order through the production
// dispatcher with its resolved params. The final document is serialized with
// `documentToTestJson` and compared to the pinned golden — identical to the
// gesture corpus's assertion shape.
//
// SELECTION SETUP: an action that operates on the selection expresses it as a
// LEADING `select_*` action in the same `actions` list — a verb the UI itself
// dispatches — so setup stays on the production dispatch path and inside the
// journaled-state model (selection is serialized Document state, OP_LOG.md §7).
// The first seeded case (`toggle_all_layers_visibility`) needs NO selection: it
// folds over ALL top-level layers, so its `actions` list is one verb with empty
// params.
//
// TRANSACTION BRACKETING: actions self-bracket. A document-mutating action
// opens its undo transaction via the `snapshot` effect and the `runEffects`
// owner commits it once at the end (naming it with the action verb). So —
// exactly like the gesture runner, and UNLIKE the operation runner which owns
// the bracket — the action runner does NOT wrap dispatch in beginTxn/commitTxn.
// Mirrors Rust's run_action_model / assert_action_test.

/// The list of action fixture files under `test_fixtures/actions/`.
/// Inc-2 mirrors the Rust ACTION_FIXTURES foundation: the layers-panel
/// "toggle all layers visibility" verb (the simplest faithful document-
/// affecting action), driven through this app's production action dispatcher.
private let actionFixtures = [
    "toggle_all_layers_visibility.json",
    "toggle_all_layers_lock.json",
    "toggle_all_layers_outline.json",
    // S4 second-branch coverage: the toggle_all_layers_* verbs branch on the
    // current uniform state (any-visible->invisible vs all-invisible->preview,
    // etc.). No setup SVG here says either, so each fixture reaches
    // the second branch by dispatching the SAME verb twice on the production
    // path. Mirrors the Rust ACTION_FIXTURES additions (symmetry enforced by
    // scripts/check_corpus_manifest.py).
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
    "menu_object_ops.json",
    // CPTRIAGE: the fill_stroke None verbs. The FIRST cases to carry an
    // `expected_panel_state` block — the document golden alone cannot see the
    // defect these were written for (a None that the panel-render state reader
    // never republished, so the Color panel's guards kept reading the old
    // colour). See ``assertActionPanelState``.
    "fill_stroke_none.json",
    // The Gradient button, held to the op layer's own goldens.
    "fill_type_actions.json",
    // The Symbols orphan dialog's Delete, held to new_symbol's golden.
    "symbol_delete_actions.json",
    // The YAML window verbs (design "the YAML window verbs run on the
    // layout-op runtime"): each seeds a pane layout and pins the layout it
    // leaves (`expected_layout`). Mirrors Rust's ACTION_FIXTURES.
    "window_actions.json",
    "state_actions.json",
    // COLORTIERS: the action-dispatch `state` scope is SELECTION-AWARE.
    // `set_fill_type_solid` on a stroke-only SELECTION must read that
    // selection's None and paint it; Rust's `build_appstate_ctx` used to read
    // the app default alone, so the click was a silent no-op there and painted
    // here. The second case pins the Mixed outcome (the declared default
    // stands — absent is not null).
    "fill_stroke_action_scope.json",
    // VIEWSEED: the FIRST fixtures anywhere in test_fixtures/ that set
    // zoom_level / view_offset. Every other case runs at the identity view,
    // where screen<->doc conversion is algebraically the identity and so cannot
    // fail (CORPUS_CENSUS.md §5.7). These cases seed a non-identity view via
    // `view` and assert the resulting view triple via `expected_view` — a fact
    // NO document golden can see, because view state is not document content.
    "view_state.json",
    // LAYERSTRUCT R1 (transcripts/LAYER_STRUCTURE.md §3): group always
    // flattens. Before R1 a selection whose members did not share one parent
    // was a silent no-op in BOTH ports, and NO fixture anywhere grouped across
    // parents — so the defect and then the ruling arrived unwatched. These
    // cases cross two layers, two sibling groups, a layer and a nested group,
    // and pin the frontmost z-slot placement that `actions.yaml` §group always
    // specified but neither port implemented. The contiguous same-parent case
    // stays pinned by `menu_group_two_rects` in menu_object_ops.json, which R1
    // must leave byte-identical.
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
    // inherited lock. `actions.yaml` §select_all always said "locked objects
    // are excluded" without saying WHOSE flag, and the two ports answered
    // differently — Rust's hand-rolled loop never checked the LAYER's, so
    // Select All swept up a locked layer's whole contents while this port
    // skipped it. Deliberately groupless in the open layer: Select All's
    // group-expansion difference (SCOPE-effective-locked.md D2 / Q2) is
    // UNRULED and would red here for a reason that is not about lock.
    "lock_inheritance_actions.json",
    // NUDGE: the arrow keys move the selection 1 pt, or 10 pt with Shift,
    // through the same doc.translate_selection a Selection-tool drag runs.
    "nudge_actions.json",
]

/// Build a Model whose document is parsed from `setupSvg`. Mirrors Rust
/// `action_state_from_svg` (loads the tree from a shared SVG fixture instead of
/// constructing layers inline) and the gesture runner's identity-view setup.
private func actionModelFromSvg(_ setupSvg: String) -> Model {
    let svg = readFixture("svg/\(setupSvg)")
    return Model(document: svgToDocument(svg))
}

/// Seed the per-tab VIEW STATE from a corpus case's optional `view` block:
/// `{zoom_level, view_offset_x, view_offset_y, viewport_w, viewport_h}`, any
/// subset, each key defaulting to whatever `Model.init` produced (the identity
/// view at the layout's default viewport).
///
/// Why this exists (VIEWSEED, CORPUS_CENSUS.md §5.7): every corpus runner in
/// both ports built its Model at the IDENTITY view, and at the identity view
/// screen<->document conversion is algebraically the identity — `(x - 0) / 1 ==
/// x`. So the multiply/divide-by-zoom half of every tool, and every
/// `doc.zoom.*` effect that reads the live view, was untestable *by
/// construction*, which is how three coordinate-space bugs (path eraser,
/// type-on-path, paintbrush) all reached the live app before anyone saw them. A
/// case that names a `view` block runs off the identity and the conversion has
/// to be right.
///
/// Cases without the block are unaffected, so the seed is additive to every
/// existing fixture. Mirrors Rust's `seed_case_view`.
private func seedCaseView(_ model: Model, _ tc: [String: Any]) {
    guard let view = tc["view"] as? [String: Any] else { return }
    func num(_ key: String) -> Double? { corpusNumber(view[key]) }
    if let v = num("zoom_level") { model.zoomLevel = v }
    if let v = num("view_offset_x") { model.viewOffsetX = v }
    if let v = num("view_offset_y") { model.viewOffsetY = v }
    if let v = num("viewport_w") { model.viewportW = v }
    if let v = num("viewport_h") { model.viewportH = v }
}

/// Seed the case's optional `paint`, the fill and the stroke in hand (each as
/// the canonical test JSON writes it, null for none). Without the key a case
/// starts from a bare model: no fill, a black stroke of 1. Mirrors Rust's
/// `seed_case_paint`.
private func seedCasePaint(_ model: Model, _ tc: [String: Any]) {
    guard let paint = tc["paint"] as? [String: Any] else { return }
    (model.defaultFill, model.defaultStroke) = paintFromTestJson(paint)
}

/// The fill and the stroke in hand in an app just started, as a case states
/// them. Mirrors Rust's `fresh_paint`.
private func freshPaint() throws -> [String: Any] {
    let app = AppDefaults(), said = paintTestJson(fill: app.fill, stroke: app.stroke)
    return try JSONSerialization.jsonObject(with: Data(said.utf8)) as! [String: Any]
}

/// OPTIONAL third assertion: `expected_view`.
///
/// View state — `zoomLevel`, `viewOffsetX`, `viewOffsetY` — is NOT document
/// content, so `documentToTestJson` cannot see it and no golden in this corpus
/// constrained it before VIEWSEED. Combined with the case's `view` seed this is
/// the whole point of the view-state family: run the action off the identity
/// view and pin the triple the view effects produce.
///
/// The comparison is EXACT (`==` on Double). Both ports evaluate the same
/// IEEE-754 double operations on the same inputs, and the fixture literals are
/// shortest-round-trip forms, so any difference is a real divergence and not a
/// formatting artifact. Cases without the block are unaffected. Mirrors Rust's
/// `assert_action_view`.
private func assertActionView(_ tc: [String: Any], _ model: Model) {
    guard let expected = tc["expected_view"] as? [String: Any] else { return }
    let name = tc["name"] as! String
    for (key, wantRaw) in expected {
        guard let want = corpusNumber(wantRaw) else {
            Issue.record("Action test '\(name)': expected_view.\(key) is not a number")
            continue
        }
        let got: Double
        switch key {
        case "zoom_level": got = model.zoomLevel
        case "view_offset_x": got = model.viewOffsetX
        case "view_offset_y": got = model.viewOffsetY
        default:
            Issue.record("""
                Action test '\(name)': expected_view names '\(key)', which is not \
                part of the view triple (zoom_level / view_offset_x / view_offset_y)
                """)
            continue
        }
        #expect(
            got == want,
            """
            Action test '\(name)': view state \(key) is \(got) but the corpus \
            pins \(want). The view transform decides which region of the \
            document the user is looking at and how every screen coordinate \
            converts, so a wrong value here is a canvas that shows the wrong thing.
            """
        )
    }
}

/// Run an action fixture and return the resulting Model. Loads the setup SVG,
/// then dispatches each `actions[i]` through the REAL
/// `LayersPanel.dispatchYamlAction` (the same generic dispatcher the UI menu
/// invokes), passing the case's resolved params. Mirrors Rust `run_action_model`
/// — state is reachable on the returned Model for cases that need it.
/// - Parameter svgText: when non-nil, the case runs against THIS SVG instead of
///   the one its `setup_svg` names. Only the container-seeding test passes it:
///   that test needs the identical action sequence replayed against a document
///   it has transformed, and re-reading the fixture would silently discard the
///   transformation. Mirrors Rust's `run_action_case(tc, &svg)`.
private func runActionModel(_ tc: [String: Any], svgText: String? = nil) -> Model {
    runActionCase(tc, svgText: svgText).model
}

/// ``runActionModel``, also returning the pane layout the case seeded
/// (`setup_layout`, a golden under `expected/`) as the actions left it, for
/// `expected_layout`. Nil when the case seeds none. Mirrors Rust's
/// `setup_layout_json` seed in `run_action_case`.
private func runActionCase(_ tc: [String: Any], svgText: String? = nil)
    -> (model: Model, layout: WorkspaceLayout?)
{
    var layout: WorkspaceLayout? = (tc["setup_layout"] as? String).map {
        testJsonToWorkspace(readFixture("expected/\($0)").trimmingCharacters(in: .whitespacesAndNewlines))
    }
    let model = svgText.map { Model(document: svgToDocument($0)) }
        ?? actionModelFromSvg(tc["setup_svg"] as! String)
    // Optional non-identity view seed (VIEWSEED) — must precede the dispatch
    // loop, since a view action reads the live zoom/pan.
    seedCaseView(model, tc)

    // Every panel's scope, initialized from its YAML defaults, as an app whose
    // panels are docked has them (`DockPanelView` initializes a scope when its
    // panel renders). A fresh Model has none, and `set_panel_state` on an
    // uninitialized scope is a no-op (as in the reference's StateStore), so a
    // case that panel-selects first -- `artboards_panel_select` before
    // `delete_artboards` -- recorded nothing here and every verb after it was a
    // no-op, while Rust's AppState seeds a scope lazily and passed. A corpus
    // SETUP gap, not an app defect: in the app the selection exists only while
    // the panel is open. Found by `artboard_actions.json` (2026-10-11).
    if let ws = WorkspaceData.load(), let panels = ws.panels() {
        for pid in panels.keys.sorted() {
            model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid))
        }
    }
    // `panel_state`: a panel's own fields as an edit before the case left them.
    // Mirrors Rust's `run_action_case_deferred`.
    for (pid, fields) in tc["panel_state"] as? [String: Any] ?? [:] {
        for (key, value) in fields as! [String: Any] {
            model.stateStore.setPanel(pid, key, value)
        }
    }
    // Optional Layers-panel selection, published where the live panel publishes
    // it (`YamlPanelBodyView`'s mirror into `layers_panel_content`). No verb
    // sets it: the native row click does. Mirrors Rust `run_action_case`.
    // The row click it stands in for also makes Layers the active panel
    // (the live panel pins it before running effects), so an unscoped
    // `set_panel_state` in the action writes the Layers panel, as it does
    // in the app. Without it the selection was never cleared here.
    if let rows = tc["layers_panel_selection"] as? [[Any]] {
        let paths: [[String: Any]] = rows.map { ["__path__": $0.map { corpusInt($0)! }] }
        model.stateStore.setPanel("layers_panel_content", "layers_panel_selection", paths)
        model.stateStore.setActivePanel("layers_panel_content")
    }

    // Install the deterministic id source for the dispatch below: a per-char
    // counter (0,1,2,…) so the FIRST minted id is "01234567" (each char =
    // alphabet[counter % 36]), byte-identical to the Rust-authored golden.
    // Cleared after dispatch so production minting (override = nil) is
    // unaffected. Mirrors Rust's run_action_model set_test_id_rng(Some(..)).
    var ctr = 0
    setTestIdRng({ defer { ctr += 1 }; return ctr })
    defer { setTestIdRng(nil) }

    // Seed the canvas selection from the fixture (when present): a list of
    // element paths ([[Int]]) written through the sanctioned NON-undoable
    // selection writer, so document-affecting verbs that read doc.selection
    // (e.g. make_compound_shape) see the intended operands. Skipped for the
    // no-selection fixtures. Mirrors Rust's run_action_model.
    if let selPaths = tc["selection"] as? [[Any]], !selPaths.isEmpty {
        let paths: [ElementPath] = selPaths.map { path in
            path.map { corpusInt($0)! }
        }
        let controller = Controller(model: model)
        controller.setSelection(paths.map { ElementSelection.all($0) })
    }

    for step in tc["actions"] as! [[String: Any]] {
        let action = step["action"] as! String
        // Params are an object of resolved literals (mirrors the production-route
        // transform tests). Default to empty.
        let params = (step["params"] as? [String: Any]) ?? [:]
        // Every menu verb runs its YAML (the deterministic id source installed
        // above covers make_instance's mint, as it does new_artboard's).
        // A case whose actions the app dispatches FROM a panel names it
        // (`panel`, row 435), and that panel's scope fills `panel.*` where the
        // app-level scope lacks a key (the Swatches panel's New Swatch reads
        // `panel.selected_library`). Without the field the dispatch is app-level.
        let panelScope = (tc["panel"] as? String).map { model.stateStore.getPanelState($0) }
        LayersPanel.dispatchYamlAction(action, model: model, params: params,
                                       panelScope: panelScope,
                                       onLayoutOp: { op in
                                           if layout != nil { layoutApply(&layout!, op) }
                                       })
    }
    return (model, layout)
}

/// OPTIONAL: `expected_layout`, a `workspace_operations/` golden the case's pane
/// layout must equal after its actions. The window verbs move panes, not the
/// document, so the document golden alone would pass a no-op. Mirrors Rust's
/// `assert_action_layout`.
private func assertActionLayout(_ tc: [String: Any], _ layout: WorkspaceLayout?) {
    guard let file = tc["expected_layout"] as? String else { return }
    let name = tc["name"] as! String
    let expected = readFixture("workspace_operations/\(file)")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let actual = layout.map(workspaceToTestJson) ?? "(no layout: the case seeds none)"
    if actual != expected {
        print("=== EXPECTED LAYOUT (\(name)) ===\n\(expected)\n=== ACTUAL ===\n\(actual)")
    }
    #expect(actual == expected, "Action test '\(name)': the layout it left is not \(file)")
}

/// OPTIONAL second assertion: `expected_panel_state`.
///
/// The document is not the only thing an action moves. A `fill_stroke` verb
/// writes an APP-LEVEL fact, and every panel that reads it back does so through
/// the port's panel-render state reader — Swift's ``buildLiveStateMap``, Rust's
/// `build_live_state_map`. Those readers are native per-port code that no
/// document golden touches, and they drifted: `set_fill_none` cleared the fill
/// in both ports while the panel-render reader kept publishing the workspace
/// default `#ffffff` (CPTRIAGE), so `color.yaml`'s fifteen slider `disabled`
/// guards, the hex field, the colour bar and Invert / Complement all read a
/// colour that was no longer there and NOTHING a user could see moved.
///
/// So a case may pin the state scope the panels actually render against. The
/// block is a SUBSET assertion — name only the keys under test — and `null` is
/// a real expectation, not "absent": publishing NSNull is the whole point,
/// because the map starts from the workspace defaults and an omitted key leaves
/// the default standing.
///
/// Cases without the block are unaffected. Mirrors Rust's
/// `assert_action_panel_state`.
private func assertActionPanelState(_ tc: [String: Any], _ model: Model) {
    guard let expected = tc["expected_panel_state"] as? [String: Any] else { return }
    let name = tc["name"] as! String
    guard let ws = WorkspaceData.load() else {
        #expect(Bool(false), "Action test '\(name)': workspace bundle failed to load")
        return
    }
    let live = buildLiveStateMap(ws: ws, model: model)
    for (key, want) in expected {
        // ABSENT is not NULL, and the docstring above says so: the reader must
        // PUBLISH the key. Asserting presence separately is what lets a `null`
        // expectation catch the regression it was written for — a port that
        // stops seeding / overlaying and omits the key instead. Coalescing the
        // two would read that omission as a published null.
        #expect(
            live.index(forKey: key) != nil,
            """
            Action test '\(name)': the panel-render state map has no key \
            '\(key)' at all. The corpus pins its VALUE, so the key must be \
            published — an absent key leaves whatever the caller had (here the \
            workspace default) standing.
            """
        )
        let got = live[key] ?? NSNull()
        // Compare through the shared canonical serializer so null / string /
        // number all read the same way the Rust arm reads them.
        let gotCanon = keyCanonValue(got)
        let wantCanon = keyCanonValue(want)
        #expect(
            gotCanon == wantCanon,
            """
            Action test '\(name)': panel-render state.\(key) is \(gotCanon) but \
            the corpus pins \(wantCanon). The panels read this map, so a wrong \
            value here is a control that renders against a fact the action \
            already changed.
            """
        )
    }
}

/// Mirror of `assertGestureTest`: replay the action sequence and compare the
/// canonical document JSON against the pinned golden, dumping EXPECTED/ACTUAL on
/// mismatch. Then apply the case's optional `expected_panel_state` block.
/// Mirrors Rust `assert_action_test`.
private func assertActionTest(_ tc: [String: Any]) {
    let name = tc["name"] as! String
    let expectedFile = tc["expected_json"] as! String
    let expected = readFixture("actions/\(expectedFile)")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let (model, layout) = runActionCase(tc)
    let actual = documentToTestJson(model.document)

    if actual != expected {
        print("=== EXPECTED (\(name)) ===")
        print(expected)
        print("=== ACTUAL (\(name)) ===")
        print(actual)
    }
    #expect(actual == expected, "Action test '\(name)' failed: canonical JSON mismatch")
    assertActionPanelState(tc, model)
    assertActionPanelScope(tc, model)
    assertActionView(tc, model)
    assertActionDialog(tc, model)
    assertActionLayout(tc, layout)
    assertActionCanUndo(tc, model)
    assertActionCanRedo(tc, model)
    // `expected_undo_steps`: an action of several writes is one step. Last, for
    // counting undoes them. Rust `assert_action_undo_steps`.
    if let want = tc["expected_undo_steps"] {
        #expect(drainUndo(model) == corpusInt(want), "Action test '\(name)': undo steps")
    }
}

/// A corpus value read as a JSON BOOLEAN, or nil. `JSONSerialization` hands a
/// number and a boolean alike as an `NSNumber`, and `1 as? Bool` is `true`
/// (`0` is `false`), so a guard written as `as? Bool` accepts `1` where Rust's
/// `as_bool()` refuses it. This tells them apart by CF type, as `keyCanonValue`
/// does (row 231).
func corpusBool(_ v: Any?) -> Bool? {
    guard let n = v as? NSNumber, CFGetTypeID(n) == CFBooleanGetTypeID() else { return nil }
    return n.boolValue
}

/// A corpus FLAG: a JSON boolean, or `false` when the key is absent or holds
/// anything else (a number included). Rust's readers of the same keys default
/// the same way (`as_bool().unwrap_or(false)`), so the two ports read a
/// malformed fixture alike; `as? Bool ?? false` read a JSON `1` as `true`
/// (row 233).
func corpusFlag(_ v: Any?) -> Bool { corpusBool(v) ?? false }

@Test func aCorpusBoolRefusesANumber() throws {
    let d = try JSONSerialization.jsonObject(
        with: Data(#"{"t": true, "f": false, "one": 1, "zero": 0, "s": "true"}"#.utf8)) as! [String: Any]
    #expect(corpusBool(d["t"]) == true, "a JSON true is true")
    #expect(corpusBool(d["f"]) == false, "a JSON false is false")
    #expect(corpusBool(d["one"]) == nil, "a JSON 1 is not a boolean")
    #expect(corpusBool(d["zero"]) == nil, "a JSON 0 is not a boolean")
    #expect(corpusBool(d["s"]) == nil, "a string is not a boolean")
    #expect(corpusBool(nil) == nil, "an absent key is not a boolean")
    #expect(corpusFlag(d["one"]) == false && corpusFlag(d["t"]) == true && corpusFlag(nil) == false,
            "a flag defaults a number and an absent key to false, as Rust's readers do")
}

/// A corpus value read as a JSON NUMBER, or nil. `JSONSerialization` hands a
/// boolean as an `NSNumber` too, and `true as? Double` is `1.0`, so a reader
/// written as `as? Double` or `(x as! NSNumber).doubleValue` reads a JSON
/// `true` where Rust's `as_f64()` refuses it. Told apart by CF type (row 237).
func corpusNumber(_ v: Any?) -> Double? {
    guard let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() else { return nil }
    return n.doubleValue
}

/// A corpus value read as a JSON INTEGER, or nil: a number that is neither a
/// boolean nor float-typed, as Rust's `as_i64()` reads (`2.0` and `2.5` are
/// floats there, and so refused). Told apart by CF type (row 237).
func corpusInt(_ v: Any?) -> Int? {
    guard let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID(),
          !CFNumberIsFloatType(n) else { return nil }
    return n.intValue
}

@Test func aCorpusNumberRefusesABoolean() throws {
    let d = try JSONSerialization.jsonObject(
        with: Data(#"{"t": true, "f": false, "two": 2, "twof": 2.0, "half": 2.5, "neg": -3, "s": "2"}"#.utf8))
        as! [String: Any]
    #expect(corpusNumber(d["two"]) == 2.0, "a JSON 2 is the number 2")
    #expect(corpusNumber(d["twof"]) == 2.0, "a JSON 2.0 is the number 2")
    #expect(corpusNumber(d["half"]) == 2.5, "a JSON 2.5 is 2.5")
    #expect(corpusNumber(d["neg"]) == -3.0, "a JSON -3 is -3")
    #expect(corpusNumber(d["t"]) == nil, "a JSON true is not a number (Swift's as? Double reads 1.0)")
    #expect(corpusNumber(d["f"]) == nil, "a JSON false is not a number")
    #expect(corpusNumber(d["s"]) == nil, "a string is not a number")
    #expect(corpusNumber(nil) == nil, "an absent key is not a number")
    #expect(corpusInt(d["two"]) == 2, "a JSON 2 is the integer 2")
    #expect(corpusInt(d["neg"]) == -3, "a JSON -3 is the integer -3")
    #expect(corpusInt(d["twof"]) == nil, "a JSON 2.0 is a float, as Rust's as_i64 reads it")
    #expect(corpusInt(d["half"]) == nil, "a JSON 2.5 is not an integer")
    #expect(corpusInt(d["t"]) == nil, "a JSON true is not an integer (Swift's as? Int reads 1)")
    #expect(corpusInt(d["s"]) == nil && corpusInt(nil) == nil, "a string or an absent key is not an integer")
    // An evaluator's output arrives as a native Swift value, not a decoded
    // NSNumber; it bridges to the same CF types, so the same reader serves
    // both (row 251, the value coercers that read both).
    let nativeTrue: Any = true, nativeHalf: Any = 2.5, nativeThree: Any = 3
    #expect(corpusNumber(nativeTrue) == nil, "a native Swift true is not a number")
    #expect(corpusNumber(nativeHalf) == 2.5 && corpusNumber(nativeThree) == 3.0, "native numbers read as numbers")
}

/// OPTIONAL assertion: `expected_can_redo` (a bool), whether the model has a
/// redo step after the case's actions. An undo returns the document to a golden
/// a no-op would also match, so without this key an undo that dropped its step
/// instead of moving it to the redo stack passes (row 229). Mirrors Rust's
/// `assert_action_can_redo`.
private func assertActionCanRedo(_ tc: [String: Any], _ model: Model) {
    guard let raw = tc["expected_can_redo"] else { return }
    let name = tc["name"] as? String ?? "?"
    guard let want = corpusBool(raw) else {
        Issue.record("Action test '\(name)': expected_can_redo is not a bool: \(raw)")
        return
    }
    #expect(model.canRedo == want,
            "Action test '\(name)': canRedo is \(model.canRedo) but the corpus pins \(want)")
}

/// The message a failed `expected_can_undo` records, naming the corpus the
/// case came from (row 246: the gesture runner reuses this check, and its
/// failures read "Action test").
func canUndoMessage(kind: String, name: String, got: Bool, want: Bool) -> String {
    "\(kind) test '\(name)': canUndo is \(got) but the corpus pins \(want)"
}

@Test func aCanUndoMessageNamesItsCorpus() {
    #expect(canUndoMessage(kind: "Gesture", name: "g", got: true, want: false)
            == "Gesture test 'g': canUndo is true but the corpus pins false")
    #expect(canUndoMessage(kind: "Action", name: "a", got: false, want: true)
            == "Action test 'a': canUndo is false but the corpus pins true")
}

/// OPTIONAL assertion: `expected_can_undo` (a bool), whether the model has an
/// undo step after the case's actions. The document and the panel scope cannot
/// see the undo stack, so a no-op that left an undo step would pass every other
/// block (row 223). Two guards each prevent it today (the action's `if` opens no
/// transaction; a transaction with no net change is dropped, OP_LOG.md §5), and
/// either alone hides the other: the key reds only with both removed (driven
/// 11-23). Mirrors Rust's `assert_action_can_undo`.
private func assertActionCanUndo(_ tc: [String: Any], _ model: Model, kind: String = "Action") {
    guard let raw = tc["expected_can_undo"] else { return }
    let name = tc["name"] as? String ?? "?"
    guard let want = corpusBool(raw) else {
        Issue.record("\(kind) test '\(name)': expected_can_undo is not a bool: \(raw)")
        return
    }
    #expect(model.canUndo == want,
            "\(canUndoMessage(kind: kind, name: name, got: model.canUndo, want: want))")
}

/// OPTIONAL assertion: `expected_dialog`, `{"id", "params": {..}, "state":
/// {..}}`, the dialog the action OPENS; `params` and `state` are SUBSETS.
/// Swift opens a dialog INTO the model's store (`open_dialog` in
/// `Effects.swift`), so it is read there. Rust defers it and opens it as the
/// web does (`assert_action_dialog`). Census lever 2.
/// A value as canonical JSON, for comparing a port's value with the corpus's.
/// `JSONSerialization` keeps a CFBoolean apart from a number, so `true` is not
/// `1`, while `72` and `72.0` agree (JSON has one number type). The dialog
/// block first used `keyCanonValue`, written for the key corpus, which has no
/// non-string scalars: it reads a parsed `1.0` as `true` and `0.0` as
/// `false`, so a Bool where the corpus pins 1 would have passed.
func jsonCanonValue(_ v: Any?) -> String {
    let wrapped: [Any] = [v ?? NSNull()]
    guard JSONSerialization.isValidJSONObject(wrapped),
          let data = try? JSONSerialization.data(withJSONObject: wrapped, options: [.sortedKeys, .fragmentsAllowed])
    else { return "<not JSON: \(String(describing: v))>" }
    return String(data: data, encoding: .utf8)!
}

@Test func jsonCanonKeepsABooleanApartFromItsNumber() throws {
    let parsed = try JSONSerialization.jsonObject(with: Data("[1.0, 0.0, true, false, 72.0]".utf8)) as! [Any]
    #expect(jsonCanonValue(parsed[0]) != jsonCanonValue(true))
    #expect(jsonCanonValue(parsed[1]) != jsonCanonValue(false))
    #expect(jsonCanonValue(parsed[2]) == jsonCanonValue(true))
    #expect(jsonCanonValue(parsed[3]) == jsonCanonValue(false))
    #expect(jsonCanonValue(parsed[0]) == jsonCanonValue(1))
    #expect(jsonCanonValue(parsed[4]) == jsonCanonValue(72))
}

private func assertActionDialog(_ tc: [String: Any], _ model: Model) {
    guard let expected = tc["expected_dialog"] as? [String: Any] else { return }
    let name = tc["name"] as! String
    let store = model.stateStore
    guard let id = store.getDialogId() else {
        #expect(Bool(false), "Action test '\(name)': expected_dialog, but no dialog is open")
        return
    }
    #expect(keyCanonValue(id) == keyCanonValue(expected["id"] ?? NSNull()),
            "Action test '\(name)': the dialog opened is '\(id)'")
    let sections: [(String, [String: Any])] = [
        ("params", store.getDialogParams() ?? [:]),
        // The dialog namespace a widget reads: stored values plus every
        // derived (`get`) key, as the reference's `eval_context` builds it.
        ("state", store.evalContext()["dialog"] as? [String: Any] ?? [:]),
    ]
    for (section, got) in sections {
        guard let want = expected[section] as? [String: Any] else { continue }
        for (key, value) in want {
            // ABSENT is not NULL: the key must be there for a null to pass.
            guard let have = got[key] else {
                #expect(Bool(false), "Action test '\(name)': the opened dialog's \(section) has no key '\(key)'")
                continue
            }
            #expect(jsonCanonValue(have) == jsonCanonValue(value),
                    "Action test '\(name)': dialog \(section).\(key) is \(jsonCanonValue(have)), the corpus pins \(jsonCanonValue(value))")
        }
    }
}

/// OPTIONAL assertion: `expected_panel_scope`, `{<panel content id>: {<key>:
/// <value>}}`, a SUBSET of the `panel.*` scope a panel renders against (the
/// shared panel store's scope for that panel). A verb that writes only a
/// panel's own state moves neither the document nor `state.*`, so before this
/// block no case could see it. Values compare as canonical JSON. Mirrors Rust
/// `assert_action_panel_scope`.
private func assertActionPanelScope(_ tc: [String: Any], _ model: Model) {
    guard let expected = tc["expected_panel_scope"] as? [String: Any] else { return }
    let name = tc["name"] as! String
    let canon = jsonCanonValue
    for (panel, keysAny) in expected {
        let keys = keysAny as! [String: Any]
        let scope = model.stateStore.getPanelState(panel)
        for (key, want) in keys {
            #expect(scope.keys.contains(key),
                    "Action test '\(name)': panel \(panel) has no key \(key) in its scope at all")
            #expect(canon(scope[key]) == canon(want),
                    "Action test '\(name)': panel \(panel).\(key) is \(canon(scope[key])) but the corpus pins \(canon(want))")
        }
    }
}

// MARK: - Container-seeded metamorphic equivalence
//
// THE RELATION, and why it is worth a whole harness:
//
//     op(group[leaf], selected)  ==  op(leaf, selected), wrapper removed
//
// NO GOLDEN IS INVOLVED. Every other arm of this file compares JasSwift against
// a Rust-authored pin, which can only ever find a DIVERGENCE. This one compares
// the app against ITSELF under a transformation that must not matter, so it can
// see a defect BOTH PORTS SHARE — and on 2026-07-29 both ports shared eight of
// them at once, every one wearing this exact shape: a function that walked
// `layers[i].children` and stopped, so a grouped element answered differently
// from a loose one.
//
// The Rust twin is `an_operation_on_a_group_equals_the_same_operation_on_its_member`
// in jas_dioxus/src/cross_language_test.rs. The two are deliberately NOT driven
// from a shared expectations file: each port asks its own question of its own
// dispatch, and where their KNOWN lists differ, the difference is a finding.
//
// MEASURED ON THE FIRST RUN, and worth stating precisely because it is easy to
// over-read: this arm seeded 22 cases and disagreed on 7 — THE SAME COUNTS AND
// THE SAME SEVEN KEYS as the Rust twin, which is why the list below could be
// written from Rust's without a single edit. That is real cross-port evidence
// (independent dispatch, independent language, same answer) and it is NOT a
// verdict on whether the seven are defects. Two ports agreeing says the
// behaviour follows the shared spec; it says nothing about whether the spec is
// right. Triage still has to happen, and it is queued with the jas/windows seat.

/// Marks a group this harness inserted, so it can be found and stripped again.
/// A name rather than a flag because the wrapper must survive a full
/// document → SVG → document round trip to reach the dispatch under test.
private let seedWrapperName = "__seed_wrapper__"

/// Container children, for the two kinds that have them. Local to the harness:
/// the production accessors are file-private to their own modules, and a test
/// that reached into them would be pinning an implementation detail rather than
/// the relation.
private func seedChildren(_ el: Element) -> [Element]? {
    switch el {
    case .group(let g): return g.children
    case .layer(let l): return l.children
    default: return nil
    }
}

private func seedWithChildren(_ el: Element, _ kids: [Element]) -> Element {
    switch el {
    case .group(let g): return .group(g.withChildren(kids))
    case .layer(let l): return .layer(l.withChildren(kids))
    default: return el
    }
}

/// Wrap the top-level element at `path` in a single-child group, IN PLACE.
///
/// In place is what makes multi-target selections safe: the wrapper takes the
/// slot its element occupied, so no sibling index moves and every path in the
/// case's `selection` stays valid while now naming a group. Returns nil when
/// the path is not a wrappable leaf, and the caller skips the case.
private func seedWrap(_ doc: Document, at path: [Int]) -> Document? {
    guard path.count == 2, path[0] >= 0, path[0] < doc.layers.count else { return nil }
    let layer = doc.layers[path[0]]
    var kids = layer.children
    guard path[1] >= 0, path[1] < kids.count else { return nil }
    let inner = kids[path[1]]
    // Leaves only. Wrapping a container would test a different relation
    // (nesting depth) and muddy which one had failed.
    if case .group = inner { return nil }
    if case .layer = inner { return nil }
    kids[path[1]] = .group(Group(children: [inner], name: seedWrapperName))
    var layers = doc.layers
    layers[path[0]] = layer.withChildren(kids)
    return doc.replacing(layers: layers)
}

/// Remove the harness's wrappers, hoisting their children into the parent's
/// slot, so the seeded result is comparable with the plain one.
private func unwrapSeeds(_ el: Element) -> Element {
    guard let kids = seedChildren(el) else { return el }
    var next: [Element] = []
    next.reserveCapacity(kids.count)
    for k in kids {
        let cleaned = unwrapSeeds(k)
        if case .group(let g) = cleaned, g.name == seedWrapperName {
            // An operation may TRANSFORM the wrapper (Scale, Rotate, Shear on a
            // selected group); compose it into each child (wrapper ∘ child)
            // rather than drop it. Mirrors Rust `unwrap_seeds` (2026-10-16).
            if let w = g.transform {
                next.append(contentsOf: g.children.map { $0.withTransformPremultiplied(w) })
            } else {
                next.append(contentsOf: g.children)
            }
        } else {
            next.append(cleaned)
        }
    }
    return seedWithChildren(el, next)
}

private func unwrapSeeds(_ doc: Document) -> Document {
    let layers: [Layer] = doc.layers.map { l in
        if case .layer(let cleaned) = unwrapSeeds(.layer(l)) { return cleaned }
        return l
    }
    return doc.replacing(layers: layers)
}

/// Actions whose MEANING changes with a container, so the relation genuinely
/// does not hold. Each carries its reason: an exemption without one is a
/// clearance, and this project has spent two days on what those cost.
private let seedExempt: [String: String] = [
    "group": "wrapping the target is the operation's own subject",
    "ungroup": "likewise, in reverse",
    "ungroup_all": "likewise",
    "promote_to_concept": "container identity is the payload",
    "make_instance": "same",
    "new_symbol": "same",
    "place_instance": "same",
    "redefine_symbol": "same: the group becomes the master",
    "detach_instances": "a group that holds an instance is no instance (PANELS.md)",
]

/// KNOWN disagreements, untriaged, pinned as QUESTIONS rather than answers.
///
/// Landing these as a list rather than as a lowered floor is deliberate: the
/// valuable direction is that a NEW disagreement reds, and that works from the
/// first run. Removing a row requires a fix or a recorded ruling — never a
/// reasoned-out "probably an artifact", which is the confident-and-wrong shape
/// this codebase keeps catching itself writing.
///
/// Triage is owned by the jas/windows seat (letter 14 §5), which reads
/// transcripts/BOOLEAN.md before forming a view.
///
/// THE FOUR `boolean.json` ROWS ARE GONE, and they went the way this comment
/// demands: a FIX, not a reasoned-out artifact. Triage (jas/windows seat,
/// 2026-07-30) read BOOLEAN.md and found both halves settled — §Operand rules
/// admits a GROUP as an operand, §Operand and paint rules gives the result the
/// frontmost operand's paint — so the implementation was applying a settled
/// rule to leaves only. The measured diff was exactly two fields, `fill` and
/// `name`: the boolean seam read `Element.fill`/`Element.stroke` raw (`nil` for
/// a container) and ran its unanimity over the WRAPPERS rather than over what
/// spoke. See `Paint` in Document/BooleanOps.swift.
///
/// THE THREE THAT STAY are artifacts of the seeding relation itself, verified
/// rather than assumed: `make_compound_shape` RETAINS its operands, so the
/// wrapper group is still present in the result by construction, and
/// `menu_lock` / `menu_hide` write the flag onto the element the path names —
/// the wrapper — which is a different element from the leaf underneath it.
private let seedKnown: Set<String> = [
    "make_compound_shape.json::make_compound_shape_two_rects",
    // The four Alt+click compound-creating variants: make_compound_shape with
    // another operation, so the wrappers survive as the compound's operands,
    // which the unwrap cannot reach. Same artifact as the row above; Rust's
    // twin lists the same four (2026-10-10).
    "boolean.json::boolean_union_compound_overlapping_rects",
    "boolean.json::boolean_subtract_front_compound_overlapping_rects",
    "boolean.json::boolean_intersection_compound_overlapping_rects",
    "boolean.json::boolean_exclude_compound_overlapping_rects",
    "menu_object_ops.json::menu_lock_two_rects",
    "menu_object_ops.json::menu_hide_two_rects",
    // Row 512's MAKE cases: the same artifact again.
    "compound_layer_actions.json::make_compound_shape_of_one_bar_turned_wears_no_transform",
    "compound_layer_actions.json::make_compound_shape_of_bars_turned_together_wears_no_transform",
    // Route 4 slice 5 (2026-10-16): Scale wraps whatever is selected, so the
    // seeded version is wrapper{group{rect}} around the same rect the plain one
    // wraps. The seed group sits inside a LIVE element, which the unwrap cannot
    // reach. Mirrors Rust's KNOWN (measured there, both documents printed).
    "transform_options_actions.json::scale_options_confirm_uniform_150",
    "transform_options_actions.json::scale_options_confirm_uniform_150_strokes_off",
    "transform_options_actions.json::scale_options_confirm_uniform_150_corners_off_named",
    "transform_options_actions.json::scale_options_confirm_copy_nonuniform",
]

/// Release and Expand reach a compound inside a selected group and select what
/// they put in its place, INSIDE the wrapper ([0,1,0], not [0,1]). The unwrap
/// remaps layers but not selection paths, so only `selection` differs; the
/// LAYERS are required to be equal. Mirrors Rust's `KNOWN_BY_SELECTION`.
private let seedKnownBySelection: Set<String> = [
    "compound_layer_actions.json::release_compound_shape_restores_its_operands",
    "compound_layer_actions.json::release_a_turned_compound_leaves_its_operands_in_place",
    "compound_layer_actions.json::expand_a_turned_compound",
    "compound_layer_actions.json::expand_compounds_of_an_old_file",
    "compound_layer_actions.json::expand_a_named_compound_carries_its_name_and_paint",
    "compound_layer_actions.json::release_compound_shapes_inside_and_beside_scaled_shapes",
    "compound_layer_actions.json::expand_compound_shapes_inside_and_beside_scaled_shapes",
]

/// Anti-vacuity floor: the number of cases the corpus can actually seed today
/// is 22, and this sits just under it. Hand-typed on purpose — it guards a
/// TRANSFORM, and the only oracle for "how many cases are seedable" is the
/// seeding walk itself, so deriving it would agree with any breakage. That is
/// the same rule check_lane_coverage.py states for which floors may be derived.
private let seedFloor = 20

/// The Swift twin of Rust's container-seeded equivalence test. See the MARK
/// comment above for the relation and why it can see what a golden cannot.
@Test func anOperationOnAGroupEqualsTheSameOperationOnItsMember() throws {
    var checked = 0
    var disagreements: [String] = []
    var seenKnown: Set<String> = []

    for fixture in actionFixtures {
        let raw = readFixture("actions/\(fixture)")
        guard let data = raw.data(using: .utf8),
              let cases = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]]
        else { continue }

        for tc in cases {
            guard let setupSvg = tc["setup_svg"] as? String,
                  let selPaths = tc["selection"] as? [[Any]], !selPaths.isEmpty
            else { continue }

            let actions = tc["actions"] as? [[String: Any]] ?? []
            let exempt = actions.contains { step in
                guard let name = step["action"] as? String else { return false }
                return seedExempt[name] != nil
            }
            if exempt { continue }

            let svg = readFixture("svg/\(setupSvg)")

            // EVERY selected leaf gets wrapped, not just a lone one. The Rust
            // twin's first cut required a SINGLE target and seeded ZERO cases —
            // the corpus is overwhelmingly two- and three-target — and only the
            // anti-vacuity floor below stopped that being reported as a clean
            // run. Repeating the mistake here would be free; the floor is why
            // it would not be silent.
            var wrapped = svgToDocument(svg)
            var any = false
            for raw in selPaths {
                let path = raw.compactMap { corpusInt($0) }
                guard path.count == raw.count else { continue }
                if let next = seedWrap(wrapped, at: path) { wrapped = next; any = true }
            }
            if !any { continue }

            let plain = runActionModel(tc)
            let seeded = runActionModel(tc, svgText: documentToSvg(wrapped))

            checked += 1
            let a = documentToTestJson(unwrapSeeds(plain.document))
            let b = documentToTestJson(unwrapSeeds(seeded.document))
            if a != b {
                let key = "\(fixture)::\(tc["name"] as? String ?? "<unnamed>")"
                let layersAgree = documentToTestJson(unwrapSeeds(plain.document).replacing(selection: []))
                    == documentToTestJson(unwrapSeeds(seeded.document).replacing(selection: []))
                if seedKnown.contains(key) || (seedKnownBySelection.contains(key) && layersAgree) {
                    seenKnown.insert(key)
                }
                else { disagreements.append(key) }
            }
        }
    }

    // ANTI-VACUITY. A walk that seeded nothing proves nothing and reads exactly
    // like agreement. This floor is the only reason the Rust twin's zero-case
    // first cut was caught, so it is not ceremony — it is the arm that has
    // already earned its keep once.
    #expect(
        checked >= seedFloor,
        """
        only \(checked) case(s) were container-seeded, below the floor of \(seedFloor). A \
        transform that silently applies to nothing reports no disagreements, \
        which is indistinguishable from agreement.
        """
    )

    // A KNOWN row that stopped disagreeing must GO — the same expiry discipline
    // the exemption ledgers carry (check_gate_consistency.py), so that fixing
    // one of these cannot leave a stale question standing behind it.
    let vanished = seedKnown.union(seedKnownBySelection).subtracting(seenKnown).sorted()
    #expect(
        vanished.isEmpty,
        """
        \(vanished.count) known disagreement(s) no longer disagree — delete the \
        rows from `seedKnown`: \(vanished.joined(separator: ", "))
        """
    )

    #expect(
        disagreements.isEmpty,
        """
        \(disagreements.count) NEW container-seeded disagreement(s) out of \
        \(checked) seeded (\(seenKnown.count) known): an operation answered \
        differently for a group than for its sole member, which is the shape \
        all eight of the 2026-07-29 defects wore.
          \(disagreements.sorted().joined(separator: "\n  "))
        """
    )
}

/// Inc-2 of the shared action-fixture corpus: replay each fixture's action
/// sequence through this app's production action-dispatch seam and assert the
/// resulting document serializes byte-identically to the Rust-authored golden.
@Test func actionCorpus() throws {
    for fixture in actionFixtures {
        let json = readFixture("actions/\(fixture)")
        let data = json.data(using: .utf8)!
        let tests = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]
        for tc in tests {
            assertActionTest(tc)
        }
    }
}

// MARK: - Key-resolution corpus (TESTING_STRATEGY.md §5 rec 3)
//
// Sibling to the GESTURE and ACTION corpora above. Where those drive the
// canvas-tool seam and the dispatch_action seam, this corpus pins the PURE
// key→action RESOLUTION step: ``resolveKeyIn(chord, shortcuts:)`` maps a
// normalized, framework-neutral key chord {key, ctrl, shift, alt, meta} to the
// bundle `shortcuts` table's {action, params} (or null). The framework
// event → chord BINDING stays on the manual floor (§5); only resolution is
// byte-gated here.
//
// Unlike the gesture/action corpora the output is NOT a document — it is the
// resolved command itself, so there is no setup_svg and no dispatch. Each
// fixture group lists `cases` (a name + chord); the runner resolves every chord
// against the once-loaded bundle `shortcuts` array and emits a CANONICAL JSON
// array of {name, result} (sorted object keys, compact) compared to the
// Rust-generated golden. The canonical serializer (``keyCanonValue``) sorts
// object keys so the byte comparison is order-independent and identical across
// the four apps. We resolve through the SAME production ``resolveKeyIn`` the
// live keyboard path is wired to in Phase 2, not a test-only shortcut. Mirrors
// Rust's run_key_test / assert_key_test.

/// Key-resolution fixture files under `test_fixtures/keys/`.
private let keyFixtures = ["key_resolution.json"]

/// Canonical JSON serializer for the key corpus: object keys are emitted in
/// sorted order, arrays in document order, strings escaped via JSON, null as
/// `null`, compact (no spaces anywhere). This is the shared cross-language
/// canonicalization — every app must produce byte-identical output for the same
/// resolved commands. Mirrors Rust `canon_value`.
private func keyCanonValue(_ v: Any) -> String {
    if v is NSNull { return "null" }
    if let dict = v as? [String: Any] {
        let body = dict.keys.sorted().map { k in
            "\(keyCanonString(k)):\(keyCanonValue(dict[k]!))"
        }
        return "{\(body.joined(separator: ","))}"
    }
    if let arr = v as? [Any] {
        let body = arr.map { keyCanonValue($0) }
        return "[\(body.joined(separator: ","))]"
    }
    if let s = v as? String { return keyCanonString(s) }
    // A nudge's `dx`/`dy` are NUMBERS. An `NSNumber` 0 or 1 also answers
    // `as? Bool`, so a number is told from a boolean by its CF type FIRST, and
    // an integral one prints as serde_json prints it (`-1`, never `-1.0`).
    if let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() {
        let d = n.doubleValue
        return d == d.rounded() && abs(d) < 1e15 ? String(Int64(d)) : "\(d)"
    }
    if let b = v as? Bool { return b ? "true" : "false" }
    return "\(v)"
}

/// Encode a Swift String as a canonical JSON string literal (quotes + standard
/// escaping), byte-matching serde_json's string encoder for the tokens that
/// occur in the corpus (e.g. the tool id `"\\"` would escape to `"\\\\"`).
private func keyCanonString(_ s: String) -> String {
    let data = try! JSONSerialization.data(
        withJSONObject: [s], options: [.withoutEscapingSlashes])
    let json = String(data: data, encoding: .utf8)!
    // JSONSerialization wraps in an array: ["..."]. Strip the brackets.
    return String(json.dropFirst().dropLast())
}

/// Resolve every chord in a fixture group against the once-loaded bundle
/// `shortcuts` table and return the canonical result array string. Mirrors Rust
/// `run_key_test`.
private func runKeyTest(_ group: [String: Any]) -> String {
    guard let ws = WorkspaceData.load() else {
        fatalError("workspace.json failed to load")
    }
    let shortcuts = (ws.data["shortcuts"] as? [Any]) ?? []
    var arr: [Any] = []
    for case let c as [String: Any] in group["cases"] as! [Any] {
        let name = c["name"] as! String
        let ch = c["chord"] as! [String: Any]
        let bool = { (k: String) in corpusFlag(ch[k]) }
        let chord = KeyChord(
            key: ch["key"] as! String,
            ctrl: bool("ctrl"),
            shift: bool("shift"),
            alt: bool("alt"),
            meta: bool("meta"))
        let cmd = resolveKeyIn(chord, shortcuts: shortcuts)
        let result: Any
        if let cmd = cmd {
            result = ["action": cmd.action, "params": cmd.params.mapValues(\.json)] as [String: Any]
        } else {
            result = NSNull()
        }
        arr.append(["name": name, "result": result] as [String: Any])
    }
    return keyCanonValue(arr)
}

/// Replay a key fixture group and compare the canonical result array against the
/// pinned golden, dumping EXPECTED/ACTUAL on mismatch. Mirrors Rust
/// `assert_key_test`.
private func assertKeyTest(_ group: [String: Any]) {
    let name = group["name"] as! String
    let expectedFile = group["expected_json"] as! String
    let expected = readFixture("keys/\(expectedFile)")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    let actual = runKeyTest(group)
    if actual != expected {
        print("=== EXPECTED (\(name)) ===")
        print(expected)
        print("=== ACTUAL (\(name)) ===")
        print(actual)
    }
    #expect(actual == expected, "Key test '\(name)' failed: canonical JSON mismatch")
}

/// The shared key-resolution corpus: resolve every fixture chord against this
/// app's production ``resolveKeyIn`` and assert the canonical result array
/// serializes byte-identically to the Rust-authored golden.
@Test func keyCorpus() throws {
    for fixture in keyFixtures {
        let json = readFixture("keys/\(fixture)")
        let data = json.data(using: .utf8)!
        let groups = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]
        for group in groups {
            assertKeyTest(group)
        }
    }
}

// MARK: - Codec field survival

// Every other codec gate in this file compares `documentToTestJson` STRINGS.
// That catches a dropped field perfectly -- but only for fields the canonical
// test-JSON itself emits, and the set of fields the BINARY codec drops is a
// strict SUBSET of the set the test-JSON drops. So no fixture, however
// saturated, can red-light a binary-codec drop through the string oracle: it
// would be normalized back to default on the way in and pass, green and
// vacuous.
//
// NOTE 2026-07-28: the SUBSET claim above was true when written and is NOT true
// now. The preservation wave extended canonical test-JSON to carry all twelve
// formerly-dropped fields, so test_json drops NOTHING. Binary dropped the two
// gradients until 2026-11-12 and twelve settings of a text until 2026-12-23;
// `everyFieldOfEveryElementComesBack` asks that of the structs now. The oracle
// got STRONGER, not weaker. This
// gate stays regardless: it is BYTE-level where the oracle is string-level.
//
// This gate compares at the MODEL level instead (Equatable on Path), which is
// what lets it see the fields the oracle cannot express. The saturated Path
// below is mirrored by `survival_saturated_path` in
// jas_dioxus/src/cross_language_test.rs and stated once in prose in the
// fixture's `saturated_path` block. See transcripts/EDIT_SEMANTICS_FREEZE.md:
// a round trip speaks to NOTHING, so it must preserve EVERYTHING.

private func survivalGradient() -> Gradient {
    Gradient(type: .radial, angle: 45, aspectRatio: 200, method: .smooth,
             dither: true, strokeSubMode: .along,
             stops: [GradientStop(color: "#ff0000", opacity: 100, location: 0, midpointToNext: 25),
                     GradientStop(color: "#0000ff", opacity: 50, location: 100, midpointToNext: 50)])
}

/// The attribute-SATURATED Path: every optional field on the kind set to a
/// non-default value. Mirrors `survival_saturated_path()` in Rust.
private func saturatedPath() -> Path {
    Path(
        d: [.moveTo(0, 0), .lineTo(10, 10), .closePath],
        fill: Fill(color: .hsb(h: 120, s: 0.5, b: 0.6, a: 0.8), opacity: 0.6),
        stroke: Stroke(color: .cmyk(c: 0.1, m: 0.2, y: 0.3, k: 0.4, a: 0.9),
                       width: 4.5, linecap: .round, linejoin: .bevel,
                       miterLimit: 7.5, align: .inside,
                       // Chosen so the SVG round trip is EXACT: the writer emits
                       // lengths in px at 4 decimal places, so a pt value whose
                       // px form is not exact at 4dp (4pt -> 5.3333px ->
                       // 3.999975pt) comes back off by ~1e-5 and the cell would
                       // read DROPPED for a PRECISION reason rather than an
                       // omission. 3/1.5/6/0.75 pt are 4/2/8/1 px exactly.
                       // Mirrored in Rust.
                       dashPattern: [3, 1.5, 6, 0.75], dashAlignAnchors: true,
                       startArrow: .closedArrow, endArrow: .circle,
                       startArrowScale: 150, endArrowScale: 75,
                       arrowAlign: .centerAtEnd, opacity: 0.75),
        widthPoints: [StrokeWidthPoint(t: 0, widthLeft: 1, widthRight: 2),
                      StrokeWidthPoint(t: 1, widthLeft: 3, widthRight: 4)],
        opacity: 0.5,
        transform: Transform(a: 2, b: 0, c: 0, d: 3, e: 5, f: 7),
        locked: true,
        visibility: .outline,
        blendMode: .multiply,
        mask: Mask(subtreeElement: .rect(Rect(x: 1.5, y: 3, width: 4.5, height: 6,
                                              fill: Fill(color: Color(r: 1, g: 1, b: 1)))),
                   clip: true, invert: true, disabled: false, linked: false,
                   unlinkTransform: Transform(a: 1, b: 0, c: 0, d: 1, e: 9, f: 9)),
        fillGradient: survivalGradient(),
        strokeGradient: survivalGradient(),
        strokeBrush: "basic/calligraphic_5",
        strokeBrushOverrides: "{\"angle\":30}",
        toolOrigin: "blob_brush",
        name: "name_path",
        id: "id_path",
        fillRule: .evenodd
    )
}

/// The attribute-SATURATED Group: the container half of this gate.
/// `isolatedBlending` and `knockoutGroup` live on Group and Layer ONLY, so a
/// saturated Path cannot reach them and the fixture's `fields` list held no
/// container field at all until 2026-07-28. Mirrors
/// `survival_saturated_group()` in Rust.
///
/// It carries a child on purpose: an EMPTY container is a shape a codec can
/// legitimately drop, which would confuse a structural loss with a field loss.
private func saturatedGroup() -> Group {
    Group(children: [.rect(Rect(x: 30, y: 40, width: 5, height: 6,
                                fill: Fill(color: Color(r: 1, g: 1, b: 1))))],
          isolatedBlending: true, knockoutGroup: true,
          name: "name_group", id: "id_group")
}

/// The Line half. Line is the one kind besides Path whose model carries
/// `widthPoints`, and it is watched for that field ONLY (the fixture's
/// `saturated_line` block says why). Every value is exact at the writer's
/// four-decimal floor and every endpoint exact in px, so the row reads DROPPED
/// only for an omission. Mirrors `survival_saturated_line()` in Rust and
/// `_survival_saturated_line()` in the reference.
private func saturatedLine() -> Line {
    Line(x1: 0, y1: 0, x2: 30, y2: 15,
         stroke: Stroke(color: Color(r: 0, g: 0, b: 0), width: 2.25),
         widthPoints: [StrokeWidthPoint(t: 0.0, widthLeft: 1.0, widthRight: 2.0),
                       StrokeWidthPoint(t: 0.5, widthLeft: 2.5, widthRight: 0.5),
                       StrokeWidthPoint(t: 1.0, widthLeft: 3.0, widthRight: 4.0)],
         name: "name_line", id: "id_line")
}

private func survivalDoc() -> Document {
    // The enclosing Layer is saturated too: Group and Layer are watched
    // SEPARATELY because every codec in both ports has a distinct construction
    // site per kind, so one can be repaired and the other missed.
    Document(rawLayers: [Layer(name: "Layer 1",
                               children: [.path(saturatedPath()), .group(saturatedGroup()),
                                          .line(saturatedLine())],
                               isolatedBlending: true, knockoutGroup: true,
                               color: "#4a90d9")],
             rawSelectedLayer: 0, rawSelection: [], rawArtboards: [],
             rawArtboardOptions: .default)
}

private func survivalFirstPath(_ d: Document) -> Path? {
    guard let l = d.layers.first, let e = l.children.first else { return nil }
    if case .path(let p) = e { return p }
    return nil
}

private func survivalFirstLayer(_ d: Document) -> Layer? { d.layers.first }

private func survivalFirstGroup(_ d: Document) -> Group? {
    guard let l = d.layers.first else { return nil }
    for e in l.children { if case .group(let g) = e { return g } }
    return nil
}

private func survivalFirstLine(_ d: Document) -> Line? {
    guard let l = d.layers.first else { return nil }
    for e in l.children { if case .line(let n) = e { return n } }
    return nil
}

/// PRESERVED / DROPPED for each watched field of `after` against `before`.
/// The key order matches the Rust `survival_row` vector.
///
/// Takes the whole DOCUMENT on each side rather than the Path alone, because
/// four of the watched fields are container fields that no leaf can carry.
private func survivalRow(_ beforeDoc: Document, _ afterDoc: Document) -> [(String, String)] {
    guard let before = survivalFirstPath(beforeDoc), let a = survivalFirstPath(afterDoc) else {
        Issue.record("codecFieldSurvival: the saturated Path did not survive the round trip AT ALL")
        return []
    }
    // The two containers. A missing one is a STRUCTURAL loss, not a field loss,
    // so it is reported as such rather than as four DROPPED rows that would
    // invite the reader to fix the wrong thing.
    guard let bl = survivalFirstLayer(beforeDoc), let al = survivalFirstLayer(afterDoc) else {
        Issue.record("codecFieldSurvival: the saturated Layer did not survive the round trip AT ALL")
        return []
    }
    guard let bg = survivalFirstGroup(beforeDoc), let ag = survivalFirstGroup(afterDoc) else {
        Issue.record("codecFieldSurvival: the saturated Group did not survive the round trip AT ALL")
        return []
    }
    guard let bn = survivalFirstLine(beforeDoc), let an = survivalFirstLine(afterDoc) else {
        Issue.record("codecFieldSurvival: the saturated Line did not survive the round trip AT ALL")
        return []
    }
    func s(_ ok: Bool) -> String { ok ? "PRESERVED" : "DROPPED" }
    return [
        ("common.locked", s(a.locked == before.locked)),
        ("common.mask", s(a.mask == before.mask)),
        ("common.mode", s(a.blendMode == before.blendMode)),
        ("common.tool_origin", s(a.toolOrigin == before.toolOrigin)),
        ("common.visibility", s(a.visibility == before.visibility)),
        ("fill_gradient", s(a.fillGradient == before.fillGradient)),
        ("fill_rule", s(a.fillRule == before.fillRule)),
        ("group.isolated_blending", s(ag.isolatedBlending == bg.isolatedBlending)),
        ("group.knockout_group", s(ag.knockoutGroup == bg.knockoutGroup)),
        ("layer.color", s(al.color == bl.color)),
        ("layer.isolated_blending", s(al.isolatedBlending == bl.isolatedBlending)),
        ("layer.knockout_group", s(al.knockoutGroup == bl.knockoutGroup)),
        ("line.width_points", s(an.widthPoints == bn.widthPoints)),
        ("stroke.align", s(a.stroke?.align == before.stroke?.align)),
        ("stroke.arrow_align", s(a.stroke?.arrowAlign == before.stroke?.arrowAlign)),
        ("stroke.dash_align_anchors", s(a.stroke?.dashAlignAnchors == before.stroke?.dashAlignAnchors)),
        // The ACTIVE slice, not the fixed six-slot array: the two ports store
        // the pattern differently (Rust [f64; 6] + dash_len, Swift a Vec), and
        // `dash_array()` / `dashPattern` is the shape they share.
        ("stroke.dash_pattern", s(a.stroke?.dashPattern == before.stroke?.dashPattern)),
        ("stroke.miter_limit", s(a.stroke?.miterLimit == before.stroke?.miterLimit)),
        ("stroke.end_arrow", s(a.stroke?.endArrow == before.stroke?.endArrow)),
        ("stroke.end_arrow_scale", s(a.stroke?.endArrowScale == before.stroke?.endArrowScale)),
        ("stroke.start_arrow", s(a.stroke?.startArrow == before.stroke?.startArrow)),
        ("stroke.start_arrow_scale", s(a.stroke?.startArrowScale == before.stroke?.startArrowScale)),
        ("stroke_brush", s(a.strokeBrush == before.strokeBrush)),
        ("stroke_brush_overrides", s(a.strokeBrushOverrides == before.strokeBrushOverrides)),
        ("stroke_gradient", s(a.strokeGradient == before.strokeGradient)),
        ("width_points", s(a.widthPoints == before.widthPoints)),
    ]
}

@Test func codecFieldSurvival() throws {
    let raw = readFixture("expected/codec_field_survival.json")
    let fx = try JSONSerialization.jsonObject(with: raw.data(using: .utf8)!) as! [String: Any]
    let fields = fx["fields"] as! [String]
    #expect(!fields.isEmpty, "codecFieldSurvival: the field list is empty")
    let survival = fx["survival"] as! [String: [String: String]]
    let overrides = (fx["port_overrides"] as! [String: Any])["entries"] as! [[String: Any]]

    let doc = survivalDoc()

    let viaJson = testJsonToDocument(documentToTestJson(doc))
    let viaBin = try binaryToDocument(documentToBinary(doc, compress: false))
    let viaSvg = svgToDocument(documentToSvg(doc))

    for (codec, rt) in [("test_json", viaJson), ("binary", viaBin), ("svg", viaSvg)] {
        let got = survivalRow(doc, rt)
        #expect(got.count == fields.count,
                "codecFieldSurvival: the gate watches \(got.count) fields, the fixture declares \(fields.count)")
        for (field, actual) in got {
            #expect(fields.contains(field),
                    "codecFieldSurvival: field '\(field)' is watched by the gate but absent from the fixture's `fields` list")
            // A `port_overrides` entry means the two ports measurably disagree
            // on this cell today; this port is asserted to produce the OTHER
            // value, so closing the divergence reds this gate until the entry
            // is deleted.
            let overrideVal = overrides.first {
                ($0["codec"] as? String) == codec && ($0["field"] as? String) == field
                    && ($0["port"] as? String) == "swift"
            }?["value"] as? String
            guard let expected = overrideVal ?? survival[codec]?[field] else {
                Issue.record("codecFieldSurvival: fixture declares no cell for \(codec)/\(field)")
                continue
            }
            let pinNote = overrideVal != nil
                ? " (a port_overrides entry pins this cell; if the divergence closed, delete the entry)"
                : ""
            #expect(expected == actual,
                    "codecFieldSurvival: \(codec)/\(field) -- fixture says \(expected), swift measured \(actual)\(pinNote)")
        }
    }
}

// MARK: - Binary wire (the byte-level gate)

// RULED 2026-07-27 together with the codec's per-tag trailing extension: every
// OTHER codec gate compares canonical test-JSON strings, and the fields the
// binary codec drops are a strict SUBSET of the fields that string oracle also
// drops. So a one-port slot mismatch in `packElement` would land SILENTLY --
// extending a format whose divergences we cannot see is not acceptable.
//
// This gate compares BYTES against ONE shared golden
// (test_fixtures/expected/binary_wire.json), which is what makes it a
// cross-port statement: a port that drifts cannot fix itself by editing its
// own literal, because there is no per-port literal to edit.
//
// Twin: `binary_wire` in jas_dioxus/src/cross_language_test.rs.

/// One element per wire tag, in the fixture's `tag_arity` key order. Mirrors
/// `wire_tag_elements()` in Rust. The CONTENT is deliberately minimal: arity
/// is a property of the tag, not of the values.
private func wireTagElements() -> [Element] {
    [
        .layer(Layer(children: [])),
        .group(Group(children: [])),
        .line(Line(x1: 0, y1: 0, x2: 1, y2: 1)),
        .rect(Rect(x: 0, y: 0, width: 1, height: 2)),
        .ellipse(Ellipse(cx: 0, cy: 0, rx: 1, ry: 1)),
        .ellipse(Ellipse(cx: 0, cy: 0, rx: 1, ry: 2)),
        .polyline(Polyline(points: [(0, 0), (1, 1)])),
        .polygon(Polygon(points: [(0, 0), (1, 1), (2, 0)])),
        .path(Path(d: [.moveTo(0, 0), .lineTo(1, 1)], fillRule: .nonzero)),
        .text(Text(x: 1, y: 2, content: "hi", fontFamily: "Arial", fontSize: 12,
                   fontWeight: "normal", fontStyle: "normal", textDecoration: "none",
                   width: 10, height: 12)),
        .textPath(TextPath(d: [.moveTo(0, 0), .lineTo(1, 1)], content: "hi", startOffset: 0,
                           fontFamily: "Arial", fontSize: 12, fontWeight: "normal",
                           fontStyle: "normal", textDecoration: "none")),
        .live(.reference(ReferenceElem(target: ElementRef("m1"), name: nil))),
    ]
}

/// Every LIVE kind, which all share `tag_arity["live"]`.
private func wireLiveElements() -> [Element] {
    [
        .live(.compoundShape(CompoundShape(operation: .union, operands: [], name: nil))),
        .live(.reference(ReferenceElem(target: ElementRef("m1"), name: nil))),
        .live(.recorded(RecordedElem(ops: [], inputs: [], name: nil))),
        .live(.generated(GeneratedElem(conceptId: "spiral", params: [:], name: nil))),
    ]
}

/// The paint a live element holds itself survives the two codecs that carry a
/// document inside the app, on every kind that can hold one. Mirrors Rust.
@Test func everyLiveKindKeepsThePaintItHoldsItself() throws {
    for plain in wireLiveElements() {
        let painted = withStroke(withFill(plain, fill: Fill(color: Color(r: 1, g: 0, b: 0))),
                                 stroke: Stroke(color: .black, width: 3))
        let doc = Document(layers: [Layer(children: [painted])], selectedLayer: 0)
        #expect(try binaryToDocument(documentToBinary(doc)).layers[0].children == [painted])
        #expect(testJsonToDocument(documentToTestJson(doc)).layers[0].children == [painted])
    }
}

/// A Transformed wrapper holds no paint of its own: `fill` answers with the
/// child's, and storing that would say it twice. Mirrors Rust.
@Test func aTransformedWrapperStoresNoPaintOfItsOwn() {
    let child = Element.rect(Rect(x: 0, y: 0, width: 1, height: 2, fill: Fill(color: .black)))
    let own = LiveVariant.transformed(TransformedElem(
        child: child, matrix: .identity, scaleStrokes: true, name: nil)).ownPaint
    #expect(own.fill == nil && own.stroke == nil)
}

/// The document a named wire case packs. Mirrors `wire_case_document` in Rust
/// -- the two constructions ARE the thing being compared, so they must stay
/// identical shape for identical shape.
private func wireCaseDocument(_ name: String) -> Document {
    func doc(_ kids: [Element]) -> Document {
        Document(layers: [Layer(children: kids)], selectedLayer: 0)
    }
    func isText(_ e: Element) -> Bool {
        if case .text = e { return true }
        if case .textPath = e { return true }
        return false
    }
    func isLiveOrLayer(_ e: Element) -> Bool {
        if case .live = e { return true }
        if case .layer = e { return true }
        return false
    }
    switch name {
    case "shapes_default":
        return doc(wireTagElements().filter { !isText($0) && !isLiveOrLayer($0) })
    case "text_default":
        return doc(wireTagElements().filter { isText($0) })
    case "live_default":
        return doc(wireLiveElements())
    case "saturated_extension":
        return doc([.path(saturatedPath())])
    default:
        fatalError("binaryWire: unknown case '\(name)'")
    }
}

private func wireHex(_ data: Data) -> String {
    data.map { String(format: "%02x", $0) }.joined()
}

private func wireUnhex(_ s: String) -> Data {
    var out = Data()
    var i = s.startIndex
    while i < s.endIndex {
        let j = s.index(i, offsetBy: 2)
        out.append(UInt8(s[i..<j], radix: 16)!)
        i = j
    }
    return out
}

@Test func binaryWire() throws {
    let raw = readFixture("expected/binary_wire.json")
    let fx = try JSONSerialization.jsonObject(with: raw.data(using: .utf8)!) as! [String: Any]

    // (1) ARITY. Every tag's packed slot count is declared as data, so a slot
    // added to one port and not the other cannot hide behind a compensating
    // change elsewhere in the array.
    let arity = fx["tag_arity"] as! [String: Int]
    var seen = Set<String>()
    for elem in wireTagElements() + wireLiveElements() {
        let label = elementTagLabel(elem)
        guard let want = arity[label] else {
            Issue.record("binaryWire: tag_arity declares no '\(label)'")
            continue
        }
        let got = packedElementSlotCount(elem)
        #expect(got == want,
                "binaryWire: TAG '\(label)' packs \(got) slots, the fixture declares \(want)")
        seen.insert(label)
    }
    #expect(seen.count == arity.count,
            "binaryWire: the gate reaches \(seen.count) tags, the fixture declares \(arity.count) -- every tag must be watched")

    // (2) BYTES. One shared golden per case, uncompressed so the pinned string
    // is the msgpack itself rather than a deflate stream.
    for case_ in fx["cases"] as! [[String: Any]] {
        let name = case_["name"] as! String
        let portHex = (case_["port_hex"] as? [String: String]) ?? [:]
        let expected = portHex["swift"] ?? (case_["hex"] as! String)
        // A case may hold its document, as canonical JSON, instead of a name.
        let held = try case_["document"].map { String(decoding: try JSONSerialization.data(withJSONObject: $0), as: UTF8.self) }
        let packed = held.map(testJsonToDocument) ?? wireCaseDocument(name)
        let got = wireHex(documentToBinary(packed, compress: false))
        let pinNote = portHex["swift"] != nil
            ? " (a port_hex entry pins this case as a live divergence; if it closed, delete the entry)"
            : ""
        #expect(got == expected,
                "binaryWire: case '\(name)' bytes changed.\(pinNote) If the codec changed on PURPOSE, regenerate from the Rust helper and update the SHARED fixture.")
        // The bytes must also decode -- a pinned string that no longer parses
        // would be a green gate over a broken codec.
        let decoded = try binaryToDocument(wireUnhex(expected))
        #expect(!decoded.layers.isEmpty, "binaryWire: case '\(name)' decoded to no layers")
        if held != nil { #expect(documentToTestJson(decoded) == documentToTestJson(packed), "binaryWire: case '\(name)' decodes to another document") }
    }
}

/// A `jas:`-prefixed attribute obliges the root `<svg>` to declare the
/// namespace: Foundation's strict XML parser rejects an undeclared prefix, and
/// it rejects the WHOLE DOCUMENT, not the attribute. `jas:tool-origin` is the
/// case the saturated survival fixture cannot see, because a saturated path
/// also carries arrowheads and the arrowheads pull the namespace in.
///
/// The element here is what Blob Brush actually commits: a tool-origin tag and
/// no arrowheads. Mirrors `svg_tool_origin_survives_without_arrowheads` in
/// jas_dioxus/src/cross_language_test.rs.
@Test func svgToolOriginSurvivesWithoutArrowheads() {
    let p = Path(d: [.moveTo(0, 0), .lineTo(10, 10)],
                 stroke: Stroke(color: Color(r: 0, g: 0, b: 0), width: 2),
                 toolOrigin: "blob_brush",
                 fillRule: .nonzero)
    let doc = Document(rawLayers: [Layer(name: "L", children: [.path(p)])],
                       rawSelectedLayer: 0, rawSelection: [], rawArtboards: [],
                       rawArtboardOptions: .default)
    let svg = documentToSvg(doc)
    #expect(svg.contains("jas:tool-origin=\"blob_brush\""),
            "the writer must emit jas:tool-origin")
    #expect(svg.contains("xmlns:jas="),
            "a jas:-prefixed attribute obliges the root <svg> to declare xmlns:jas; emitted SVG was:\n\(svg)")

    let back = svgToDocument(svg)
    let kids = back.layers.first?.children ?? []
    #expect(kids.count == 1,
            "the round-tripped document lost its content entirely (\(kids.count) children) -- an undeclared namespace prefix makes the strict parser reject the whole file")
    if case .path(let q)? = kids.first {
        #expect(q.toolOrigin == "blob_brush", "tool origin did not survive the SVG round trip")
    }
}

/// THE LAYERS TYPE FILTER, driven from the shared corpus.
///
/// `test_fixtures/view_state/layers_type_filter.json` is the single definition
/// of this algorithm; the twin reader is
/// `layers_type_filter_matches_the_shared_corpus` in
/// jas_dioxus/src/cross_language_test.rs.
///
/// It exists because this filter had NO test on either side for months while the
/// two ports disagreed. jas_dioxus derived each row's type by parsing its
/// DISPLAY LABEL, so an element the artist had NAMED escaped the filter
/// entirely; this port always matched on the element. Neither behaviour was
/// watched, because in jas_dioxus the filter was inline in a render function and
/// here it was a private method on a SwiftUI view — reachable only by rendering
/// it.
///
/// Per-port value tests now pin each half (`LayersTypeFilterTests` here). This
/// one exists for a different reason: two hand-written suites agree on the day
/// they are written and drift afterwards. The corpus is what makes both ports
/// THE TYPE TOKEN IS DERIVED FROM THE ELEMENT, NOT FROM ITS TAG.
///
/// `test_fixtures/view_state/element_type_tokens.json` is the single
/// definition; the twin reader is `element_type_tokens_match_the_shared_corpus`
/// in jas_dioxus/src/cross_language_test.rs.
///
/// The model used to carry a `circle` kind AND an `ellipse` kind, and the token
/// was whichever tag the SVG had — provenance, not geometry, since scaling
/// composes a matrix onto `transform` and never touches the radii. JYH ruled
/// 2026-07-30 that one round kind survives and `circle` becomes derived.
///
/// The decisive row is `[0, 1]`: an `<ellipse rx=20 ry=20>` and a `<circle
/// r=20>` are the same shape, so they must answer the same token. Under the old
/// tag-based rule they did not.
@Test func elementTypeTokensMatchTheSharedCorpus() throws {
    let raw = readFixture("view_state/element_type_tokens.json")
    let spec = try JSONSerialization.jsonObject(with: raw.data(using: .utf8)!) as! [String: Any]
    let setup = spec["setup_svg"] as! String
    let doc = svgToDocument(readFixture("svg/\(setup)"))

    let rows = spec["rows"] as! [[String: Any]]
    let min = corpusInt(spec["min_rows"])!
    // Anti-vacuity declared BY THE DATA, so the floor cannot drift out of step
    // with the corpus it guards.
    #expect(rows.count == min,
            "walked \(rows.count) row(s) against a declared floor of \(min)")

    for row in rows {
        let path = (row["path"] as! [Any]).map { corpusInt($0)! }
        let want = row["token"] as! String
        let why = row["why"] as? String ?? ""
        #expect(layersTypeValue(doc.getElement(path)) == want,
                "type token at \(path) should be \(want) — \(why)")
    }
}

/// `<circle>` SURVIVES A ROUND TRIP even though the model no longer has a
/// circle kind: the writer re-derives the tag from the radii AS THEY WILL BE
/// PRINTED.
///
/// The mirror is pinned too, and it is a REWRITE we accept rather than a
/// property we achieved: an `<ellipse rx=20 ry=20>` comes back out as
/// `<circle>`. Someone who authored that ellipse deliberately will see it
/// change. That is the price of one kind, recorded so it is a decision and not
/// a surprise.
///
/// THE SECOND HALF, added after the render-path audit, is the SUB-PRECISION
/// case: the tag used to be decided by an exact `rx == ry` while the
/// coordinates were printed at four decimals, so radii differing below the
/// printed precision were written as `<ellipse rx="20" ry="20">` -- a file that
/// reopens EXACTLY round. The tag flipped to `<circle>` on the very next save
/// and the derived type token flipped with it. The twin is
/// `round_ellipses_serialize_as_circle_and_squashed_ones_do_not` in
/// jas_dioxus/src/cross_language_test.rs, over the same two fixtures.
@Test func roundEllipsesSerializeAsCircleAndSquashedOnesDoNot() throws {
    let doc = svgToDocument(readFixture("svg/circle_ellipse_mix.svg"))
    let out = documentToSvg(doc)
    #expect(out.components(separatedBy: "<circle").count - 1 == 2,
            "both round shapes should emit <circle>; got:\n\(out)")
    #expect(out.components(separatedBy: "<ellipse").count - 1 == 1,
            "only the rx != ry shape should emit <ellipse>; got:\n\(out)")
    #expect(documentToSvg(svgToDocument(out)) == out,
            "svg -> doc -> svg is not idempotent")

    // THE TAG DESCRIBES WHAT WAS PRINTED. Hand-derived expectations for
    // `svg/ellipse_radii_below_print_precision.svg` (pt = px * 0.75, and the
    // writer prints px at four decimals):
    //   [0, 0] rx=20.00001px ry=20.00002px. The radii differ, but both print
    //          "20.0000" -> "20". Written as an <ellipse> the file would say
    //          rx == ry and reopen round, so the tag must be <circle> from the
    //          start.
    //   [0, 1] rx=20px ry=20.0002px. That difference IS printed, so this one
    //          stays an <ellipse> on every trip -- the guard against a fix that
    //          rounds harder than the writer does.
    let sub = svgToDocument(
        readFixture("svg/ellipse_radii_below_print_precision.svg"))
    let out1 = documentToSvg(sub)
    #expect(out1.components(separatedBy: "<circle").count - 1 == 1,
            "radii differing below the printed precision must be written as <circle>; got:\n\(out1)")
    #expect(out1.components(separatedBy: "<ellipse").count - 1 == 1,
            "radii differing above the printed precision must stay <ellipse>; got:\n\(out1)")

    // svg -> doc -> svg -> doc: what was written reads back as what was
    // written, and the type token agrees with the tag.
    let sub1 = svgToDocument(out1)
    #expect(layersTypeValue(sub1.getElement([0, 0])) == "circle",
            "the <circle> we wrote must read back as a round ellipse")
    #expect(layersTypeValue(sub1.getElement([0, 1])) == "ellipse",
            "the <ellipse> we wrote must read back squashed")

    // ... and the next save does not move, in tag or in token.
    let out2 = documentToSvg(sub1)
    #expect(out2 == out1,
            "the tag is not stable across save-and-reopen:\n\(out1)\n\(out2)")
    let sub2 = svgToDocument(out2)
    #expect(layersTypeValue(sub2.getElement([0, 0])) == "circle",
            "type token flipped on the second trip")
    #expect(layersTypeValue(sub2.getElement([0, 1])) == "ellipse",
            "type token flipped on the second trip")
}

/// answer to ONE source.
///
/// The rows carry TYPES, not labels — a vector spelled as display names would
/// re-enact the defect inside the corpus meant to prevent it.
@Test func layersTypeFilterMatchesTheSharedCorpus() throws {
    let raw = readFixture("view_state/layers_type_filter.json")
    let root = try JSONSerialization.jsonObject(
        with: Data(raw.utf8)) as! [String: Any]
    let vectors = root["vectors"] as! [[String: Any]]
    let minVectors = corpusInt(root["min_vectors"])!

    // Anti-vacuity, EXACT rather than slack: a reader that walked zero vectors
    // asserts nothing and is indistinguishable from a clean run. The floor is
    // declared BY THE DATA, so it cannot drift out of step with the fixture it
    // describes — the shape check_preservation_corpus.py established.
    #expect(vectors.count == minVectors,
            "walked \(vectors.count) vector(s) against a declared floor of \(minVectors)")

    for v in vectors {
        let name = v["name"] as? String ?? "<unnamed>"
        let rows: [(path: ElementPath, typeValue: String)] =
            (v["rows"] as! [[String: Any]]).map {
                (path: $0["path"] as! [Int], typeValue: $0["type"] as! String)
            }
        let hidden = Set((v["hidden"] as! [String]))
        let want = Set((v["expected_keep"] as! [[Int]]))

        let got = layersTypeFilterKeep(rows, hidden: hidden)

        // SCAFFOLDING vs CONTENT. A surviving row whose own type is hidden is
        // here only to reach a descendant — carried, never matched, and
        // rendered dimmed (JYH, council 2026-07-30). The fixture DERIVES this
        // as `keep \ visible` rather than hand-writing it, so it cannot drift
        // from the keep-set it describes.
        let wantAncestorOnly = Set((v["expected_ancestor_only"] as! [[Int]]))
        let gotAncestorOnly = Set(got.filter { path in
            rows.contains { $0.path == path && hidden.contains($0.typeValue) }
        })
        #expect(gotAncestorOnly == wantAncestorOnly,
                "vector `\(name)`: ancestor-only set — kept \(gotAncestorOnly.sorted { $0.lexicographicallyPrecedes($1) }), expected \(wantAncestorOnly.sorted { $0.lexicographicallyPrecedes($1) })")

        #expect(got == want,
                "vector `\(name)`: kept \(got.sorted { $0.lexicographicallyPrecedes($1) }), expected \(want.sorted { $0.lexicographicallyPrecedes($1) })")
    }
}

/// THE FILTER MENU — which declared item becomes which KIND of row, and what
/// each kind does when clicked.
///
/// Driven from the `menu` block of
/// `test_fixtures/view_state/layers_type_filter.json`; the twin reader is
/// `layers_filter_menu_matches_the_shared_corpus` in
/// jas_dioxus/src/cross_language_test.rs.
///
/// THE DEFECT IT CLOSES was jas_dioxus's alone (shipped 2026-07-30):
/// `render_layers_filter_dropdown` collected every item carrying a `label` and a
/// `value` and never read its declared `type`, so the `All` row — an ACTION —
/// rendered as a thirteenth checkbox and clicking it checked the token
/// `__all__`, which no element answers, blanking the tree. `renderDropdown` here
/// dispatched on the declared type from the day both were written.
///
/// THAT IS EXACTLY WHY THIS VECTOR IS SHARED RATHER THAN A RUST-SIDE FIX. The
/// two ports were written the same day, one from the other, and disagreed within
/// hours in a way neither port's own suite could see — the menu was private
/// render code on both sides. Pinning the correct port costs one reader and buys
/// the guarantee that this port cannot drift INTO the defect later.
@Test func layersFilterMenuMatchesTheSharedCorpus() throws {
    let raw = readFixture("view_state/layers_type_filter.json")
    let root = try JSONSerialization.jsonObject(with: Data(raw.utf8)) as! [String: Any]
    let menu = root["menu"] as! [String: Any]

    let items = menu["items"] as! [[String: Any]]
    // Anti-vacuity declared BY THE DATA, exact rather than slack.
    #expect(items.count == corpusInt(menu["min_items"])!,
            "walked \(items.count) menu item(s) against the declared floor")

    let rows = layersFilterMenuRows(items)

    // (1) THE PARTITION. An action-typed item is NOT a type toggle, and an item
    //     that declares no type it recognises is neither.
    let gotToggles = rows.filter { $0.kind == .toggle }.map { $0.value }
    let wantToggles = menu["expected_toggle_values"] as! [String]
    #expect(gotToggles == wantToggles,
            "the toggle rows are not the declared toggle rows — an action row rendered as a checkbox is the 2026-07-30 defect")

    let gotActions: [[String]] = rows.compactMap { r in
        if case .action(let a) = r.kind { return [r.label, r.value, a] }
        return nil
    }
    let wantActions: [[String]] = (menu["expected_action_rows"] as! [[String: Any]]).map {
        [$0["label"] as! String, $0["value"] as! String, $0["action"] as! String]
    }
    #expect(gotActions == wantActions, "the action rows are not the declared action rows")

    let tree: [(path: ElementPath, typeValue: String)] =
        (menu["tree"] as! [[String: Any]]).map {
            (path: $0["path"] as! [Int], typeValue: $0["type"] as! String)
        }
    func keepOf(_ hidden: Set<String>) -> Set<ElementPath> {
        layersTypeFilterKeep(tree, hidden: hidden)
    }

    // (2) INVOKING THE ACTION yields the everything-visible state.
    let vectors = menu["action_vectors"] as! [[String: Any]]
    #expect(vectors.count == corpusInt(menu["min_action_vectors"])!,
            "walked \(vectors.count) action vector(s) against the declared floor")
    for v in vectors {
        let name = v["name"] as? String ?? "<unnamed>"
        let action = v["action"] as! String
        let before = Set(v["checked_before"] as! [String])

        let got = layersCheckedAfterAction(action, before)
        var effective: Set<String>
        if v["expected_checked_after"] is NSNull {
            #expect(got == nil,
                    "vector `\(name)`: an action this port does not know must be REFUSED, not answered with a guess — got \(String(describing: got))")
            effective = before
        } else {
            let want = Set(v["expected_checked_after"] as! [String])
            #expect(got == want, "vector `\(name)`: checked set after")
            effective = want
        }

        let hidden = layersHiddenFromChecked(effective)
        #expect(hidden == Set(v["expected_hidden_after"] as! [String]),
                "vector `\(name)`: hidden set after")
        #expect(keepOf(hidden) == Set(v["expected_keep_after"] as! [[Int]]),
                "vector `\(name)`: the tree after the click")
    }

    // (3) THE REGRESSION ITSELF, as the blank tree it produced in the other port.
    let d = menu["defect_if_the_action_row_were_a_toggle"] as! [String: Any]
    let hidden = layersHiddenFromChecked(Set(d["checked"] as! [String]))
    #expect(hidden.count == corpusInt(d["expected_hidden_count"])!,
            "checking a token no element answers must hide the WHOLE vocabulary")
    #expect(keepOf(hidden) == Set(d["expected_keep"] as! [[Int]]),
            "the defect's blank tree is not what the fixture records")
}

// MARK: - Rect corner promotion (ratified answer (3))

/// A Partial move on a Rect flattens its rounding into the emitted Polygon and
/// remaps the control-point selection onto the corner runs. Twin of Rust's
/// `rect_corner_promotion`, which generates the vectors
/// (`regenerate_rect_corner_promotion`); the reference reads them too.
@Test func rectCornerPromotion() throws {
    let raw = readFixture("algorithms/rect_corner_promotion.json")
    let fx = try JSONSerialization.jsonObject(with: raw.data(using: .utf8)!) as! [String: Any]
    let vectors = fx["vectors"] as! [[String: Any]]
    #expect(vectors.count >= 7, "rectCornerPromotion: only \(vectors.count) vectors")
    func num(_ a: Any?) -> Double { corpusNumber(a)! }
    for v in vectors {
        let name = v["name"] as! String
        let r = v["rect"] as! [String: Any]
        let before = Element.rect(Rect(x: num(r["x"]), y: num(r["y"]),
                                       width: num(r["width"]), height: num(r["height"]),
                                       rx: num(r["rx"]), ry: num(r["ry"])))
        let kind = SelectionKind.partial(SortedCps((v["cps"] as! [NSNumber]).map { $0.intValue }))
        let after = before.moveControlPoints(kind, dx: num(v["dx"]), dy: num(v["dy"]))
        let want = v["expected"] as! [String: Any]
        switch (want["kind"] as! String, after) {
        case ("polygon", .polygon(let p)):
            let w = want["points"] as! [[NSNumber]]
            #expect(p.points.count == w.count,
                    "\(name): point count \(p.points.count) != \(w.count)")
            for (i, (g, e)) in zip(p.points, w).enumerated() {
                #expect(abs(g.0 - e[0].doubleValue) < 1e-9 && abs(g.1 - e[1].doubleValue) < 1e-9,
                        "\(name): point \(i) \(g) != (\(e[0]), \(e[1]))")
            }
        case ("rect", .rect(let e)):
            for (k, g) in [("x", e.x), ("y", e.y), ("width", e.width), ("height", e.height),
                           ("rx", e.rx), ("ry", e.ry)] {
                #expect(abs(g - num(want[k])) < 1e-9, "\(name): \(k) \(g) != \(num(want[k]))")
            }
        default:
            Issue.record("\(name): expected \(want["kind"] as! String), got \(after)")
        }
        let remapped = remapCpSelectionAfterMove(before, after, kind)
        let wantCps = (v["remapped_cps"] as! [NSNumber]).map { $0.intValue }
        guard case .partial(let s) = remapped else {
            Issue.record("\(name): a Partial move remapped to .all"); continue
        }
        #expect(s.toArray() == wantCps, "\(name): remapped_cps \(s.toArray()) != \(wantCps)")
    }
}

// MARK: - FLOATSPELL: one spelling of a full-precision Double, both ports

/// Twin of Rust's `algorithm_float_format_vectors`. Expected values are
/// computed from the RULE in Python, not read out of either port.
@Test func testAlgorithmFloatFormat() throws {
    let json = readFixture("algorithms/float_format.json")
    let data = json.data(using: .utf8)!
    let doc = try JSONSerialization.jsonObject(with: data) as! [String: Any]
    let cases = doc["cases"] as! [[String: Any]]
    #expect(!cases.isEmpty, "float_format corpus is empty")

    var exponentCases = 0
    for c in cases {
        let v = corpusNumber(c["value"])!
        let want = c["expected"] as! String
        let got = fmtFull(v)
        #expect(got == want, "fmtFull(\(v)) gave \(got), want \(want)")
        // Round-trip: the whole point of "shortest that round-trips".
        #expect(Double(got)?.bitPattern == v.bitPattern,
                "fmtFull(\(v)) = \(got) does not read back as the same Double")
        #expect(!got.contains("e") && !got.contains("E"),
                "fixed notation only, got \(got)")
        if "\(v)".contains("e") { exponentCases += 1 }
    }
    // ANTI-VACUITY: this corpus exists for the exponent boundary; if it holds
    // none, it is not watching the hazard.
    #expect(exponentCases >= 6,
            "corpus must carry exponent-boundary values; found \(exponentCases)")
}

// MARK: - Panel-key resolution (test_fixtures/panel_keys/)
//
// STATUS-jas item 8 class L step 2: a chord on a focused panel resolves against
// that panel's `keyboard:` rows, found at any depth, to {action, params} or null.
// The reference and Rust run the same file. Compared through `keyCanonValue`, so
// a path param's `__path__` marker and an evaluated number compare as JSON.
@Test func panelKeyCorpus() {
    guard let corpus = try? JSONSerialization.jsonObject(
            with: Data(readFixture("panel_keys/panel_key_resolution.json").utf8)) as? [String: Any],
          let cases = corpus["cases"] as? [[String: Any]],
          let ws = WorkspaceData.load(),
          let panels = ws.data["panels"] as? [String: Any] else {
        Issue.record("panel_key_resolution.json or the bundle failed to load")
        return
    }
    #expect(cases.count >= 20, "positive control: only \(cases.count) cases")
    var resolved = 0
    for c in cases {
        let name = c["name"] as? String ?? "?"
        let panel: Any = c["panel_spec"] ?? panels[c["panel"] as? String ?? ""] ?? [String: Any]()
        let ch = c["chord"] as? [String: Any] ?? [:]
        let flag = { (k: String) in corpusFlag(ch[k]) }
        let chord = KeyChord(key: ch["key"] as? String ?? "", ctrl: flag("ctrl"), shift: flag("shift"),
                             alt: flag("alt"), meta: flag("meta"))
        let got: Any = resolvePanelKey(panel, chord: chord, context: c["ctx"] as? [String: Any] ?? [:])
            .map { ["action": $0.action, "params": $0.params] as [String: Any] } ?? NSNull()
        if !(got is NSNull) { resolved += 1 }
        #expect(keyCanonValue(got) == keyCanonValue(c["expected"] ?? NSNull()), "case \(name)")
    }
    #expect(resolved >= 10, "positive control: only \(resolved) cases resolved to an action")
}

// MARK: - THE §6 PANEL FORMS (O96 72(b), Swift half; Rust first in `ffi_script_replay::replay_forms`)
//
// `row`, the modifiers on a panel step, `double_click` (a click, then the
// double), a key after a panel step, `read: panel`, reads at any step, and
// `app_state.panels`. Every read-back in step order; a step that changes
// nothing is recorded `unchanged`, a refusal ends the replay and keeps the
// reads before it. A `row` step's event BUBBLES to the nearest node on its path
// that declares it (TESTING.md section 6), exactly as the Rust runner's.

/// A path from a row item, a plain index list or a `__path__` marker.
private func formsPath(_ v: Any?) -> [Int]? {
    WidgetEvent.rowPath(v)
}

/// The node an event on `widget` in row `row` goes to, and the scope it runs
/// in: the rows come from the enclosing `foreach.source`, evaluated in `scope`
/// by the app's evaluator; the event bubbles to the nearest node on the path,
/// the widget first, that declares it. `bubbledTo` names that node when it is
/// not the widget. Refusals mirror the Rust runner's, by name.
private func formsRowTarget(_ content: Any?, widget: String, event: String, row: [Int],
                            scope: [String: Any], exact: Bool = false, withKey: String? = nil, at: [Int]? = nil)
    -> Result<(node: [String: Any], scope: [String: Any], bubbledTo: String?), FormsRefusal> {
    func contains(_ n: Any?) -> Bool {
        guard let d = n as? [String: Any] else { return false }
        if d["id"] as? String == widget { return true }
        for k in ["children", "do"] {
            if let a = d[k] as? [Any], a.contains(where: contains) { return true }
            if let c = d[k] as? [String: Any], contains(c) { return true }
        }
        return false
    }
    var chain: [([String: Any], [String: Any])] = []
    var repeats = 0
    var node = content as? [String: Any] ?? [:]
    var sc = scope
    while true {
        chain.append((node, sc))
        if node["id"] as? String == widget { break }
        if node["foreach"] is [String: Any], let template = node["do"] as? [String: Any] {
            guard contains(template) else { return .failure(FormsRefusal("widget `\(widget)` is not in the panel")) }
            repeats += 1
            if let at {
                // Row 281: `at`, the repeat's iteration by index. Mirrors Rust's
                // RowAddr::At: one address per widget, so a repeat of document
                // elements (a tree, `row`'s form) refuses it by name.
                guard let all = WidgetEvent.rowBindings(node, scope: sc) else {
                    return .failure(FormsRefusal("widget `\(widget)` is not in the panel"))
                }
                if all.rows.contains(where: { $0.path != nil }) {
                    return .failure(FormsRefusal("`\(widget)` repeats once per document element of `\(all.source)`; address it by `row`, not `at`"))
                }
                guard repeats - 1 < at.count else {
                    return .failure(FormsRefusal("`at` names \(at.count) index(es) and `\(widget)` sits under more repeats"))
                }
                let k = at[repeats - 1]
                guard k >= 0, k < all.rows.count else {
                    return .failure(FormsRefusal("at \(at): index \(k) is past the \(all.rows.count) row(s) of `\(all.source)`"))
                }
                sc[all.name] = all.rows[k].data
                node = template
                continue
            }
            // The one row binding the shell also uses (``WidgetEvent/rowBinding``).
            switch WidgetEvent.rowBinding(node, scope: sc, row: row) {
            case .failure(let x): return .failure(FormsRefusal(x.why))
            case .success(let (name, data)): sc[name] = data
            }
            node = template
            continue
        }
        guard let next = (node["children"] as? [Any])?.compactMap({ $0 as? [String: Any] }).first(where: contains) else {
            return .failure(FormsRefusal("widget `\(widget)` is not in the panel"))
        }
        node = next
    }
    if let at {
        if repeats == 0 { return .failure(FormsRefusal("`at` on `\(widget)`, which no foreach repeats")) }
        if at.count != repeats {
            return .failure(FormsRefusal("`at` names \(at.count) index(es) and `\(widget)` sits under \(repeats) repeat(s)"))
        }
    } else {
        if repeats == 0 { return .failure(FormsRefusal("`row` on `\(widget)`, which no foreach repeats")) }
        if repeats > 1 { return .failure(FormsRefusal("`\(widget)` sits under \(repeats) foreach repeats; that address is `at`")) }
    }
    // A text field's own events do not bubble (§6: an `input` on a field that
    // declares none fires nothing), so the target is the widget itself.
    if exact { return .success((chain.last!.0, chain.last!.1, nil)) }
    // The nearest node on the path that carries `withKey` (a row's
    // `context_menu:`), in the row's scope.
    if let key = withKey {
        guard let at = chain.lastIndex(where: { $0.0[key] != nil }) else {
            return .failure(FormsRefusal("no node on `\(widget)`'s path in row \(row) declares a \(key)"))
        }
        return .success((chain[at].0, chain.last!.1, nil))
    }
    func declares(_ n: [String: Any]) -> Bool {
        ((n["behavior"] as? [Any]) ?? []).contains { (($0 as? [String: Any])?["event"] as? String ?? "click") == event }
    }
    guard let at = chain.lastIndex(where: { declares($0.0) }) else {
        return .failure(FormsRefusal("no node on `\(widget)`'s path in row \(row) declares `\(event)`"))
    }
    let target = chain[at]
    let bubbled = at == chain.count - 1 ? nil : ((target.0["id"] as? String) ?? "the row's container")
    // The scope is the innermost one: every row binding the walk made.
    return .success((target.0, chain.last!.1, bubbled))
}

/// F6 (row 145, TESTING.md section 6): the field a row step leaves SHOWN on its
/// row, which then holds key focus, as every shell focuses the field an inline
/// rename shows. A shown field is a repeated `text_input` that declares
/// `bind.visible` and whose `visible` holds in the row's scope; its text is
/// what its `bind.value` shows. A field with no `visible` bind is always shown
/// and takes focus only by an `input` step. Two shown fields on one row are
/// refused by name, because which one has focus is not then a fact the yaml states.
private func formsShownField(_ content: Any?, row: [Int], scope: [String: Any])
    -> Result<(widget: String, text: String)?, FormsRefusal> {
    var ids: [String] = []
    func walk(_ n: Any?) {
        if let a = n as? [Any] { a.forEach(walk); return }
        guard let d = n as? [String: Any] else { return }
        if d["type"] as? String == "text_input", let id = d["id"] as? String,
           (d["bind"] as? [String: Any])?["visible"] != nil { ids.append(id) }
        walk(d["children"]); walk(d["do"])
    }
    walk(content)
    var shown: [(widget: String, text: String)] = []
    for id in ids {
        // A field no foreach repeats is not on a row; that miss is not an error.
        guard case .success(let t) = formsRowTarget(content, widget: id, event: "", row: row, scope: scope, exact: true),
              let bind = t.node["bind"] as? [String: Any], let vis = bind["visible"] as? String else { continue }
        guard evaluate(vis, context: t.scope).toBool() else { continue }
        let text = (bind["value"] as? String).map { evaluate($0, context: t.scope).toStringCoerce() } ?? ""
        shown.append((id, text))
    }
    if shown.count > 1 {
        return .failure(FormsRefusal("row \(row) shows \(shown.count) fields (\(shown.map(\.widget).joined(separator: ", "))); which holds key focus is not stated"))
    }
    return .success(shown.first)
}

/// F1c (row 145): the hover that expands a collapsed container (layers.yaml,
/// "Hovering over a collapsed container for 500ms auto-expands it").
private let formsHoverExpandMs = 500.0

/// F1c (row 145, spec's SPEC-coll rule): an `into` drag that hovers `target`
/// long enough removes it from `collapsed_paths`; nothing else is touched.
/// The runner computes it from the rule, never from a shell's hover tick.
private func formsHoverExpand(_ pid: String, _ target: [Int], model: Model) {
    guard let state = formsPanelState(pid, model: model) else { return }
    let paths = ((state["collapsed_paths"] as? [Any]) ?? []).compactMap { formsPath($0) }
    guard paths.contains(target) else { return }
    let kept = paths.filter { $0 != target }
    if setModelHeldPanelState(pid, "collapsed_paths", paths: kept, model: model) { return }
    model.stateStore.setPanel(pid, "collapsed_paths", kept.map { ["__path__": $0] as [String: Any] })
}

/// Why a row drag's `drag_move` / `drag_end` on `node` cannot be delivered by
/// this runner, or nil: an entry that declares an action or effects would read
/// `event.drop_*` / `event.hover_ms`, which ``PanelWidgetEvents/behavior``
/// cannot pass (the fork's `drag_end` → `move_elements`).
private func formsDragEntryRefusal(_ node: [String: Any], event: String) -> String? {
    let acting = ((node["behavior"] as? [Any]) ?? []).compactMap { $0 as? [String: Any] }
        .filter { ($0["event"] as? String) == event && ($0["action"] != nil || $0["effects"] != nil) }
    return acting.isEmpty ? nil
        : "`\(event)` declares an action that reads the drop's event fields, which this runner cannot pass yet"
}

/// A panel menu's items, canonical (design section 8 form 4): each node with a
/// label, in declared order (separators omitted), as `{action, params,
/// enabled, checked}`. `enabled` and `checked` are the app's own predicates
/// in the menu's context (``panelMenuContext``); `checked` is null for an item
/// with no `checked_when`. Nil when there is no such panel.
private func formsPanelMenuItems(_ pid: String, model: Model, layout: WorkspaceLayout) -> [[String: Any]]? {
    guard let panel = WorkspaceData.load()?.panel(pid) else { return nil }
    let ctx = panelMenuContext(pid, layout: layout, model: model)
    return formsPanelMenuNodes(panel).map { o in
        let cmd = commandWithParams(o)
        let checked: Any = panelMenuCheckedExpr(pid, cmd) == nil ? NSNull() : panelMenuIsChecked(pid, cmd, ctx: ctx)
        return ["action": o["action"] ?? NSNull(), "params": o["params"] ?? [String: Any](),
                "enabled": panelMenuIsEnabled(pid, cmd, ctx: ctx), "checked": checked]
    }
}

/// A panel's `menu:` nodes that are items (they carry a label).
private func formsPanelMenuNodes(_ panel: [String: Any]) -> [[String: Any]] {
    ((panel["menu"] as? [Any]) ?? []).compactMap { $0 as? [String: Any] }.filter { $0["label"] != nil }
}

/// The dock kind and address that hold panel content `pid` in `layout`, as
/// the app dispatches a panel-menu pick (``panelDispatch``).
private func formsPanelKindAndAddr(_ pid: String, _ layout: WorkspaceLayout) -> (PanelKind, PanelAddr)? {
    for (_, dock) in layout.anchored {
        for (gi, group) in dock.groups.enumerated() {
            if let pi = group.panels.firstIndex(where: { panelKindToContentId($0) == pid }) {
                return (group.panels[pi], PanelAddr(group: GroupAddr(dockId: dock.id, groupIdx: gi), panelIdx: pi))
            }
        }
    }
    return nil
}

private struct FormsRefusal: Error { let why: String; init(_ w: String) { why = w } }

/// A panel's declared `state:` keys from the store, canonical: paths as index
/// arrays at any depth. The panel is seeded with its defaults first, as the
/// dock opens it.
private func formsPanelState(_ pid: String, model: Model) -> [String: Any]? {
    guard let ws = WorkspaceData.load(), ws.panel(pid) != nil else { return nil }
    let defaults = ws.panelStateDefaults(pid)
    if !model.stateStore.hasPanel(pid) { model.stateStore.initPanel(pid, defaults: defaults) }
    func canon(_ v: Any?) -> Any {
        if let d = v as? [String: Any] {
            if d.count == 1, let p = d["__path__"] { return canon(p) }
            return d.mapValues { canon($0) }
        }
        if let a = v as? [Any] { return a.map { canon($0) } }
        return v ?? NSNull()
    }
    var out: [String: Any] = [:]
    for k in defaults.keys { out[k] = canon(model.stateStore.getPanel(pid, k)) }
    // A declared key the app holds on the MODEL is read there, as the panel
    // menu's context reads it (``panelMenuContext``): Layers' isolation_stack.
    for (k, v) in modelHeldPanelState(pid, model: model) where defaults[k] != nil { out[k] = canon(v) }
    return out
}

/// Replay `script` with the §6 panel forms. Mirrors Rust `replay_forms`.
private func replayForms(_ script: [String: Any]) -> Result<[[String: Any]], FormsRefusal> {
    guard let steps = script["steps"] as? [[String: Any]] else { return .failure(FormsRefusal("a script has steps")) }
    // The ruled `app_state` form, parsed by the SAME code the live app's test
    // FIFO `seed` verb runs (ScriptPanelSeeds, row 275 (b)).
    let seeds: [ScriptPanelSeeds.Seed]
    switch ScriptPanelSeeds.parse(script["app_state"]) {
    case .success(let s): seeds = s
    case .failure(let why): return .failure(FormsRefusal(why.description))
    }
    var out: [[String: Any]] = []
    var stopped = false
    var focus: String? = nil
    // The text field that holds key focus after an `input` step, and the text
    // it holds (§6: `input` sets a field's text; the key after it goes to the
    // widget that holds key focus). Re-resolved at each use, because the row's
    // scope (`panel.renaming_element`) moves under it.
    var field: (pid: String, widget: String, row: [Int]?, text: String)? = nil
    // The dock layout a panel-menu pick dispatches through, as the app holds one.
    var layout = WorkspaceLayout.defaultLayout()
    // The context menu a row `secondary_press` opened: (panel, the node that
    // declares `context_menu:`, the row's scope). Only the very next step can
    // pick from it (design section 8 form 2).
    var menuOpen: (pid: String, node: [String: Any], scope: [String: Any])? = nil
    // The focus is a fact of step ORDER (a panel step takes it, a pointer or
    // menu step gives it to the canvas), so a key with no panel focus goes to
    // the gesture runner as a canvas key, as the Rust runner sends it.
    var events: [[String: Any]] = [["kind": "script_step", "index": -1, "step": [:] as [String: Any]]]
    var focused = false
    for (i, st) in steps.enumerated() {
        if let kind = st["kind"] as? String, ["press", "move", "release", "double_click"].contains(kind) {
            focused = false
            events.append(["kind": "script_step", "index": i, "step": ["__pointer": true]])
            events.append(st)
        } else if st["key"] != nil, !focused {
            if corpusFlag(st["meta"]) {
                events.append(["kind": "script_step", "index": i, "step": ["__refuse": "meta on a key the canvas route does not take"]])
                continue
            }
            var ev: [String: Any] = ["kind": "key", "key": st["key"]!]
            for m in ["ctrl", "shift", "alt"] { if let v = st[m] { ev[m] = v } }
            events.append(ev)
        } else {
            if st["panel"] != nil { focused = true }
            if st["menu"] != nil || st["panel_menu"] != nil || st["dialog"] != nil { focused = false }
            events.append(["kind": "script_step", "index": i, "step": st])
        }
    }
    let tc: [String: Any] = ["name": script["item"] ?? "forms", "setup_svg": script["setup_svg"]!,
                             "tool": script["tool"]!, "app_state": [:] as [String: Any], "events": events]
    _ = runGestureModel(tc, opening: true) { ev, model in
        let i = ev["index"] as! Int
        let st = ev["step"] as! [String: Any]
        if stopped { return }
        func refuse(_ why: String) { out.append(["step": i, "refused": why]); stopped = true }
        if i == -1 {
            ScriptPanelSeeds.apply(seeds, model: model)
            return
        }
        let opened = menuOpen
        menuOpen = nil
        if st["__pointer"] != nil { focus = nil; field = nil; return }
        if let why = st["__refuse"] as? String { return refuse(why) }
        let flag = { (k: String) in corpusFlag(st[k]) }
        let mods: [String: Any] = ["shift": flag("shift"), "alt": flag("alt"), "ctrl": flag("ctrl"), "meta": false]
        // A widget by id, or by `row` with no bubbling, in the scope the dock
        // renders the panel with.
        func resolve(_ pid: String, _ widget: String, _ row: [Int]?)
            -> Result<(node: [String: Any], scope: [String: Any]), FormsRefusal> {
            let ws = WorkspaceData.load()!
            guard let panel = ws.panel(pid) else { return .failure(FormsRefusal("UnknownPanel \(pid)")) }
            if !model.stateStore.hasPanel(pid) { model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid)) }
            let scope = buildPanelBodyContext(ws: ws, model: model, contentId: pid, opacityPanel: OpacityPanelState())
            if let row = row {
                return formsRowTarget(panel["content"], widget: widget, event: "", row: row, scope: scope, exact: true)
                    .map { (node: $0.node, scope: $0.scope) }
            }
            guard let node = WidgetEvent.findWidget(in: panel["content"], id: widget) else {
                return .failure(FormsRefusal("widget `\(widget)` is not in the panel"))
            }
            return .success((node: node, scope: scope))
        }
        func record(_ r: WidgetEvent.Result) {
            switch r.outcome {
            case "committed": break
            case "inert": out.append(["step": i, "unchanged": true])
            default: refuse("\(r.outcome): \(r.reason ?? "")")
            }
        }
        if let kind = st["read"] as? String {
            switch kind {
            case "document":
                out.append(["step": i, "read": "document", "value": documentToTestJson(model.document)])
            case "panel":
                let pid = st["panel"] as? String ?? ""
                guard let state = formsPanelState(pid, model: model) else { return refuse("UnknownPanel \(pid)") }
                out.append(["step": i, "read": "panel", "panel": pid, "value": state])
            case "panel_menu":
                let pid = st["panel"] as? String ?? ""
                guard let items = formsPanelMenuItems(pid, model: model, layout: layout) else { return refuse("UnknownPanel \(pid)") }
                out.append(["step": i, "read": "panel_menu", "panel": pid, "value": items])
            case "tree":
                // Form (e): the rows the tree DRAWS, level 2 only.
                out.append(["step": i, "read": "tree", "value": "NOT APPLICABLE (read: tree is level 2 only)"])
            case "dialog":
                // The open dialog's id, or null when none is open (row 275).
                out.append(["step": i, "read": "dialog", "value": model.stateStore.getDialogId() ?? NSNull()])
            default:
                refuse("read: \(kind) is not delivered by this runner")
            }
        } else if let key = st["key"] as? String, let f = field {
            // The field that holds key focus takes the key as its `keydown`,
            // with its text as `event.value`. Typing is the `input` form, so
            // a key the field declares nothing for is refused, never dropped.
            switch resolve(f.pid, f.widget, f.row) {
            case .failure(let r): return refuse(r.why)
            case .success(let t):
                let r = PanelWidgetEvents(model: model, panelId: f.pid, scope: t.scope)
                    .textEntry(t.node, event: "keydown", text: f.text, key: key, modifiers: mods)
                if r.outcome == "inert" { return refuse("UnboundFieldKey \(f.widget): \(key)") }
                record(r)
                field = nil
                focus = f.pid
            }
        } else if let key = st["key"] as? String {
            guard let pid = focus else {
                return refuse("a key with no panel focus is a gesture key; this runner takes keys after a panel step only")
            }
            guard pid == "layers_panel_content" else { return refuse("no panel key route for \(pid)") }
            let command = flag("ctrl") || flag("meta")
            let chord = KeyChord(key: key, ctrl: command, shift: flag("shift"), alt: flag("alt"))
            if !LayersPanel.treeKey(chord, model: model) {
                // Row 119 (row 76's ruling), mirroring Rust `jas_dispatch_action`:
                // an UNMODIFIED key no row binds is refused; a COMMAND chord
                // continues on the key route (`routeKey`), as the menubar does.
                guard command else { return refuse("UnboundPanelKey \(pid): \(key)") }
                switch routeKey(key, KeyMods(shift: flag("shift"), ctrl: true, alt: flag("alt")), toolTakes: { _ in false }) {
                case .undo: model.undo()
                case .redo: model.redo()
                case .unhandled: return refuse("KeyUnhandled \(key)")
                case let other: return refuse("a fall-through route the forms runner does not mirror: \(other)")
                }
            }
        } else if let pid = st["panel_menu"] as? String {
            // Design section 8 form 3: the item whose action is the step's and
            // whose declared params equal every param the step names; labels
            // are never used. It runs as a person's pick does (``panelDispatch``).
            focus = nil
            field = nil
            guard let panel = WorkspaceData.load()?.panel(pid),
                  let items = formsPanelMenuItems(pid, model: model, layout: layout) else { return refuse("UnknownPanel \(pid)") }
            let nodes = formsPanelMenuNodes(panel)
            let want = st["action"] as? String ?? ""
            let named = (st["params"] as? [String: Any]) ?? [:]
            let hits = nodes.indices.filter { n in
                nodes[n]["action"] as? String == want && named.allSatisfy { k, v in
                    ((nodes[n]["params"] as? [String: Any])?[k]).map { "\($0)" == "\(v)" } ?? false
                }
            }
            guard hits.count == 1 else { return refuse("`\(want)` is \(hits.count) item(s) of \(pid)'s menu, not one") }
            guard items[hits[0]]["enabled"] as? Bool == true else { return refuse("the menu item `\(want)` is disabled") }
            guard let (kind, addr) = formsPanelKindAndAddr(pid, layout) else { return refuse("no dock holds \(pid)") }
            // The command the live menu dispatches for this item, from the
            // app's own builder (``menuItems(fromRaw:)``): a radio member
            // carries its params folded in, any other item its bare action.
            // Rebuilding it here (`commandWithParams` for every item) sent a
            // command the app never sends (row 275).
            let built = menuItems(fromRaw: (panel["menu"] as? [Any]) ?? []).filter {
                if case .separator = $0 { return false }
                return true
            }
            guard built.count == nodes.count else { return refuse("the menu builder made \(built.count) items for \(nodes.count) entries of \(pid)") }
            let cmd: String
            switch built[hits[0]] {
            case .action(_, let c, _), .toggle(_, let c), .radio(_, let c, _): cmd = c
            case .separator, .submenu: return refuse("the menu item `\(want)` is a submenu, which this runner does not open")
            }
            panelDispatch(kind, cmd: cmd, addr: addr, layout: &layout, model: model)
        } else if let want = st["context_menu"] as? String {
            // Design section 8 form 2: the item whose action, RESOLVED at open,
            // is the step's and whose declared params equal every param the step
            // names. It runs through the engine's door
            // (``PanelWidgetEvents/contextMenuItem``), which refuses a disabled
            // item and evaluates the params as a behaviour's.
            guard let m = opened else { return refuse("a context_menu step must directly follow a row secondary_press") }
            let items = (m.node["context_menu"] as? [Any]) ?? []
            let named = (st["params"] as? [String: Any]) ?? [:]
            let hits = items.indices.filter { n in
                guard let item = items[n] as? [String: Any], let a = item["action"] as? String,
                      evaluateText(a, context: m.scope) == want else { return false }
                return named.allSatisfy { k, v in
                    ((item["params"] as? [String: Any])?[k]).map { "\($0)" == "\(v)" } ?? false
                }
            }
            guard hits.count == 1 else { return refuse("`\(want)` is \(hits.count) item(s) of the row's context_menu, not one") }
            record(PanelWidgetEvents(model: model, panelId: m.pid, scope: m.scope).contextMenuItem(m.node, index: hits[0]))
            focus = m.pid
        } else if let menuId = st["menu"] as? String {
            focus = nil
            field = nil
            if !runScriptMenuStep(menuId, model: model) { refuse("the menu item did not run") }
        } else if let pid = st["panel"] as? String {
            guard let widget = st["widget"] as? String, let event = st["event"] as? String else {
                return refuse("a panel step names a widget and an event")
            }
            if flag("meta") { return refuse("meta on a panel step is refused (TESTING.md section 6)") }
            // Row 281: `at`, each enclosing generic repeat's iteration index.
            let at: [Int]?
            if let a = st["at"] {
                guard let p = formsPath(a) else { return refuse("at \(a) is not a list of indices") }
                at = p
            } else {
                at = nil
            }
            if at != nil && st["row"] != nil {
                return refuse("a panel step names its widget by `row` or by `at`, not both")
            }
            if at != nil && (event == "secondary_press" || event == "drag" || st["to"] != nil || st["hover_ms"] != nil) {
                return refuse("`at` on a \(event) step is not delivered by this runner")
            }
            let row: [Int]?
            if let r = st["row"] {
                guard let p = formsPath(r) else { return refuse("row \(r) is not a path") }
                row = p
            } else {
                row = nil
            }
            // Design section 8 form 1: a row `secondary_press` opens the
            // `context_menu:` of the nearest node on the widget's path, with
            // the row as its `node`. It dispatches nothing of its own.
            if event == "secondary_press" {
                guard let r = row else { return refuse("a secondary_press names its `row`") }
                let ws = WorkspaceData.load()!
                guard let panel = ws.panel(pid) else { return refuse("UnknownPanel \(pid)") }
                if !model.stateStore.hasPanel(pid) { model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid)) }
                // Row 257 D3: the press first runs the row's own
                // `secondary_press`, as every shell does before it opens the
                // menu (an unselected row becomes the sole selection); on a
                // selected row it is `inert`, recorded `unchanged`. A panel
                // whose rows declare none sends nothing.
                let pressScope = buildPanelBodyContext(ws: ws, model: model, contentId: pid, opacityPanel: OpacityPanelState())
                if case .success(let t) = formsRowTarget(panel["content"], widget: widget, event: "secondary_press",
                                                         row: r, scope: pressScope) {
                    record(PanelWidgetEvents(model: model, panelId: pid, scope: t.scope)
                        .behavior(t.node, event: "secondary_press", modifiers: mods))
                    if stopped { return }
                }
                // The selection may have moved: the menu is resolved in the scope as it now stands.
                let scope = buildPanelBodyContext(ws: ws, model: model, contentId: pid, opacityPanel: OpacityPanelState())
                switch formsRowTarget(panel["content"], widget: widget, event: "", row: r, scope: scope, withKey: "context_menu") {
                case .failure(let x): return refuse(x.why)
                case .success(let t): menuOpen = (pid, t.node, t.scope)
                }
                field = nil
                focus = pid
                return
            }
            // F1 (row 137, section 6): the row's three declared events,
            // `drag_start` on the pressed row, `drag_move` and `drag_end` on
            // the target. A drag event whose entry declares an action is
            // refused by name: this route cannot pass its `event.drop_*`.
            if event == "drag" || st["to"] != nil || st["hover_ms"] != nil {
                guard event == "drag", let to = st["to"] as? [String: Any], let toRow = formsPath(to["row"]) else {
                    return refuse("a row drag needs `to`: {row, zone}")
                }
                guard let zone = to["zone"] as? String, ["before", "into", "after"].contains(zone) else {
                    return refuse("a row drag's zone is before, into or after")
                }
                guard let pressed = row else { return refuse("a row drag names its pressed `row`") }
                field = nil
                let ws = WorkspaceData.load()!
                guard let panel = ws.panel(pid) else { return refuse("UnknownPanel \(pid)") }
                if !model.stateStore.hasPanel(pid) { model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid)) }
                for (name, at) in [("drag_start", pressed), ("drag_move", toRow), ("drag_end", toRow)] {
                    // F1c (row 145): the hover over the target expands it before the drop.
                    if name == "drag_end", zone == "into", (corpusNumber(st["hover_ms"]) ?? 0) >= formsHoverExpandMs {
                        formsHoverExpand(pid, toRow, model: model)
                    }
                    let scope = buildPanelBodyContext(ws: ws, model: model, contentId: pid, opacityPanel: OpacityPanelState())
                    switch formsRowTarget(panel["content"], widget: widget, event: name, row: at, scope: scope) {
                    case .failure(let r): return refuse(r.why)
                    case .success(let t):
                        if let to = t.bubbledTo { out.append(["step": i, "event": name, "bubbled_to": to]) }
                        // An entry that declares no act runs nothing in any
                        // port: recorded `unchanged` without a door call, as
                        // Rust's runner records it.
                        guard name == "drag_start" || formsDragEntryRefusal(t.node, event: name) != nil else {
                            out.append(["step": i, "unchanged": true])
                            continue
                        }
                        if name != "drag_start", let why = formsDragEntryRefusal(t.node, event: name) { return refuse(why) }
                        record(PanelWidgetEvents(model: model, panelId: pid, scope: t.scope)
                            .behavior(t.node, event: name, modifiers: mods))
                        if stopped { return }
                    }
                }
                focus = pid
                return
            }
            let kind = WidgetEvent.findWidget(in: WorkspaceData.load()?.panel(pid)?["content"], id: widget)?["type"] as? String
            let textForm = kind == "text_input" && ["input", "blur", "commit"].contains(event)
            let pickForm = kind.map { WidgetEvent.itemKinds.contains($0) } == true && event == "commit"
            if at != nil && (textForm || pickForm) {
                return refuse("`at` on a \(event) step of a text or pick widget is not delivered by this runner")
            }
            if textForm || pickForm {
                switch resolve(pid, widget, row) {
                case .failure(let r): return refuse(r.why)
                case .success(let t):
                    let route = PanelWidgetEvents(model: model, panelId: pid, scope: t.scope)
                    let value = st["value"] as? String
                    if pickForm {
                        field = nil
                        record(route.pick(t.node, value: value ?? "", alt: flag("alt")))
                        focus = pid
                        return
                    }
                    // The field's text: what an `input` typed into this same
                    // field, else what its `bind.value` shows.
                    var text = ((t.node["bind"] as? [String: Any])?["value"] as? String)
                        .map { evaluate($0, context: t.scope).toStringCoerce() } ?? ""
                    if let f = field, f.pid == pid, f.widget == widget, f.row == row { text = f.text }
                    if let v = value { text = v }
                    switch event {
                    case "input":
                        // §6: sets the text, fires the declared `input` once,
                        // and the field keeps key focus.
                        let r = route.textEntry(t.node, event: "input", text: text, modifiers: mods)
                        record(r)
                        field = (pid, widget, row, text)
                    case "commit":
                        // §6: a commit types the value, then presses Enter.
                        field = nil
                        record(route.textEntry(t.node, event: "keydown", text: text, key: "Enter", modifiers: mods))
                    default:
                        field = nil
                        record(route.textEntry(t.node, event: "blur", text: text, modifiers: mods))
                    }
                    focus = pid
                }
                return
            }
            field = nil
            // An `at` step takes the row walk too; its `row` argument is then
            // unread (formsRowTarget picks each iteration by `at`'s index).
            guard let rowPath = row ?? at.map({ _ in [] }) else {
                // Addressed by id: the existing level-1 route, which refuses a
                // repeated widget as the engine does.
                if !runScriptPanelStep(st, model: model, modifiers: mods) { refuse("the panel act did not run (NotAddressable or refused)") }
                focus = pid
                return
            }
            let ws = WorkspaceData.load()!
            guard let panel = ws.panel(pid) else { return refuse("UnknownPanel \(pid)") }
            if !model.stateStore.hasPanel(pid) { model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid)) }
            for name in event == "double_click" ? ["click", "double_click"] : [event] {
                let scope = buildPanelBodyContext(ws: ws, model: model, contentId: pid, opacityPanel: OpacityPanelState())
                switch formsRowTarget(panel["content"], widget: widget, event: name, row: rowPath, scope: scope, at: at) {
                case .failure(let r): return refuse(r.why)
                case .success(let t):
                    if let to = t.bubbledTo { out.append(["step": i, "event": name, "bubbled_to": to]) }
                    let route = PanelWidgetEvents(model: model, panelId: pid, scope: t.scope)
                    let kind = t.node["type"] as? String ?? ""
                    let result = WidgetEvent.clickKinds.contains(kind) && name == "click"
                        ? route.click(t.node, modifiers: mods) : route.behavior(t.node, event: name, modifiers: mods)
                    switch result.outcome {
                    case "committed": break
                    case "inert": out.append(["step": i, "unchanged": true])
                    default: return refuse("\(result.outcome): \(result.reason ?? "")")
                    }
                }
            }
            focus = pid
            // F6 (row 145): a field the step left shown on its row holds key focus.
            let after = buildPanelBodyContext(ws: ws, model: model, contentId: pid, opacityPanel: OpacityPanelState())
            switch formsShownField(panel["content"], row: rowPath, scope: after) {
            case .failure(let r): return refuse(r.why)
            case .success(let f): field = f.map { (pid, $0.widget, rowPath, $0.text) }
            }
        } else if let want = st["dialog"] as? String {
            // A DIALOG step (row 275): a widget of the OPEN dialog, by id,
            // through the route the dialog view takes (``dialogEventRoute``,
            // the dialog-action corpus's own). The step names the dialog it
            // expects, so a route that opened another one is refused.
            focus = nil
            field = nil
            guard let open = model.stateStore.getDialogId() else {
                return refuse("the step names dialog `\(want)`, and no dialog is open")
            }
            guard open == want else { return refuse("the step names dialog `\(want)`; the open dialog is `\(open)`") }
            guard let widget = st["widget"] as? String else { return refuse("a dialog step names no widget") }
            guard let spec = WorkspaceData.load()?.dialog(open), WidgetEvent.findWidget(in: spec["content"], id: widget) != nil else {
                return refuse("widget `\(widget)` is not in dialog `\(open)`")
            }
            var dev: [String: Any] = ["address": ["id": widget], "event": st["event"] as? String ?? "click"]
            if let v = st["value"] { dev["value"] = v }
            if let why = dialogEventRoute(dev, model: model) { return refuse(why) }
        } else {
            let form = ["context_menu"].first { st[$0] != nil }
            refuse(form.map { "the `\($0)` form is not delivered by this runner" } ?? "\(st) is not a step this runner knows")
        }
    }
    return .success(out)
}

private let formsLayers = "layers_panel_content"

private func formsLayersScript(_ steps: [[String: Any]], appState: [String: Any]? = nil) -> [String: Any] {
    var s: [String: Any] = ["item": "forms.arm", "setup_svg": "complex_document.svg", "tool": "selection", "steps": steps]
    if let a = appState { s["app_state"] = a }
    return s
}

private func formsClickRow(_ row: [Int], _ mods: [String] = []) -> [String: Any] {
    var st: [String: Any] = ["panel": formsLayers, "widget": "lp_name", "row": row, "event": "click"]
    for m in mods { st[m] = true }
    return st
}

private let formsReadLayers: [String: Any] = ["read": "panel", "panel": formsLayers]

private func formsPanelReads(_ out: [[String: Any]]) -> [[String: Any]] {
    out.filter { $0["read"] as? String == "panel" }.compactMap { $0["value"] as? [String: Any] }
}

private func formsRefusal(_ out: [[String: Any]]) -> String? {
    out.compactMap { $0["refused"] as? String }.first
}

private func formsSelection(_ read: [String: Any]) -> [[Int]] {
    ((read["layers_panel_selection"] as? [Any]) ?? []).compactMap { formsPath($0) }
}

private func formsRun(_ script: [String: Any]) -> [[String: Any]] {
    switch replayForms(script) {
    case .success(let out): return out
    case .failure(let r): Issue.record("did not start: \(r.why)"); return []
    }
}

/// The tree's row paths in draw order, from the app's own `element_tree`.
private func formsTreeOrder() -> [[Int]] {
    let model = Model(document: documentForOpen(readFixture("svg/complex_document.svg")))
    let ws = WorkspaceData.load()!
    let scope = buildPanelBodyContext(ws: ws, model: model, contentId: formsLayers, opacityPanel: OpacityPanelState())
    let rows = ((scope["active_document"] as? [String: Any])?["element_tree"] as? [Any]) ?? []
    return rows.compactMap { formsPath(($0 as? [String: Any])?["path"]) }
}

@Test func formsARowClickOnTheNameSelectsThatRowByBubbling() {
    for row in [[0, 1], [1]] {
        let out = formsRun(formsLayersScript([formsClickRow(row), formsReadLayers]))
        #expect(formsRefusal(out) == nil, "\(out)")
        #expect(out.contains { $0["bubbled_to"] is String }, "lp_name declares no click: \(out)")
        #expect(formsPanelReads(out).first.map(formsSelection) == [row], "\(out)")
    }
}

@Test func formsAShiftClickExtendsAndAPlainClickAfterItReplaces() {
    let out = formsRun(formsLayersScript([
        formsClickRow([0, 1]), formsClickRow([0, 0], ["shift"]), formsReadLayers,
        formsClickRow([1]), formsReadLayers,
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    let reads = formsPanelReads(out)
    #expect(reads.count == 2)
    let extended = reads.first.map(formsSelection) ?? []
    #expect(extended.count >= 2 && extended.contains([0, 1]) && extended.contains([0, 0]), "Shift extends: \(extended)")
    #expect(reads.last.map(formsSelection) == [[1]], "a plain click replaces")
}

@Test func formsAnEyeClickRunsOnTheEyeWithoutBubbling() {
    let out = formsRun(formsLayersScript([
        ["panel": formsLayers, "widget": "lp_eye", "row": [1], "event": "click"], formsReadLayers, ["read": "document"],
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    #expect(!out.contains { $0["bubbled_to"] is String }, "\(out)")
    #expect(out.compactMap { $0["read"] as? String } == ["panel", "document"])
}

/// The element at `path` in a `document` read-back, and the read's selection.
private func formsDocElement(_ json: String?, _ path: [Int]) -> [String: Any]? {
    guard let data = json?.data(using: .utf8),
          let doc = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else { return nil }
    var level = doc["layers"] as? [Any] ?? []
    var node: [String: Any]? = nil
    for i in path {
        guard i < level.count, let n = level[i] as? [String: Any] else { return nil }
        node = n
        level = n["children"] as? [Any] ?? []
    }
    return node
}

private func formsDocReads(_ out: [[String: Any]]) -> [String] {
    out.compactMap { $0["read"] as? String == "document" ? $0["value"] as? String : nil }
}

/// A Layers row widget's action writes the DOCUMENT, not only the panel: its
/// `doc.op` and `snapshot` effects run through the dispatcher that holds
/// them, as the Mac tree's own clicks do (``LayersPanel/eyeClick``). Until
/// 2026-11-06 this route ran them with Align's table alone, which has no
/// `doc.op`, so every document read in M3's control read the setup (the
/// panel half moved, the document did not, and no arm asked).
@Test func formsALayersRowActionWritesTheDocument() {
    let cases: [(widget: String, row: [Int], field: String, want: String)] = [
        ("lp_eye", [0, 1], "visibility", "outline"),
        ("lp_lock", [0, 0], "locked", "1"),  // JSONSerialization reads `true` back as 1
    ]
    for c in cases {
        let out = formsRun(formsLayersScript([
            ["panel": formsLayers, "widget": c.widget, "row": c.row, "event": "click"], ["read": "document"],
        ]))
        #expect(formsRefusal(out) == nil, "\(c.widget): \(out)")
        let el = formsDocElement(formsDocReads(out).first, c.row)
        #expect(el.map { "\($0[c.field] ?? "nil")" } == c.want, "\(c.widget) on \(c.row): \(el.map { "\($0[c.field] ?? "nil")" } ?? "no element")")
    }
    // The select square selects its element (doc.op select_path).
    let out = formsRun(formsLayersScript([
        ["panel": formsLayers, "widget": "lp_select", "row": [0, 1], "event": "click"], ["read": "document"],
    ]))
    let sel = formsDocReads(out).first.flatMap { $0.data(using: .utf8) }
        .flatMap { (try? JSONSerialization.jsonObject(with: $0)) as? [String: Any] }?["selection"] as? [Any]
    #expect((sel ?? []).count == 1, "lp_select on [0,1] selects one element: \(String(describing: sel))")
    // And one undo step: undo restores the setup (the snapshot opened a transaction).
    let undo = formsRun(formsLayersScript([
        ["panel": formsLayers, "widget": "lp_eye", "row": [0, 1], "event": "click"], ["read": "document"],
        ["menu": "menu_undo"], ["read": "document"],
    ]))
    let vis = formsDocReads(undo).map { formsDocElement($0, [0, 1])?["visibility"] as? String ?? "nil" }
    #expect(vis == ["outline", "preview"], "the click writes, undo restores: \(vis) \(undo)")
}

@Test func formsAKeyAfterAPanelStepGoesToThePanelsKeyboardRows() {
    let order = formsTreeOrder()
    #expect(order.count >= 7, "\(order)")
    guard let at = order.firstIndex(of: [0, 1]), at + 1 < order.count else {
        Issue.record("[0,1] has no row below it: \(order)"); return
    }
    let out = formsRun(formsLayersScript([formsClickRow([0, 1]), ["key": "ArrowDown"], formsReadLayers]))
    #expect(formsRefusal(out) == nil, "\(out)")
    #expect(formsPanelReads(out).first.map(formsSelection) == [order[at + 1]], "\(out)")
}

@Test func formsReadPanelReadsExactlyTheDeclaredStateKeys() {
    let declared = WorkspaceData.load()!.panelStateDefaults(formsLayers).keys.sorted()
    #expect(declared.contains("layers_panel_selection"))
    let out = formsRun(formsLayersScript([formsClickRow([0, 2]), formsReadLayers]))
    let read = formsPanelReads(out).first ?? [:]
    #expect(read.keys.sorted() == declared)
    let bytes = (try? JSONSerialization.data(withJSONObject: read, options: [.sortedKeys])) ?? Data()
    #expect(!String(decoding: bytes, as: UTF8.self).contains("__path__"), "a path reads as an index array")
}

@Test func formsAppStateSeedsADeclaredPanelKeyAsPaths() {
    let seeded = formsRun(formsLayersScript([formsReadLayers],
        appState: ["panels": [formsLayers: ["collapsed_paths": [[0]]]]]))
    #expect(((formsPanelReads(seeded).first?["collapsed_paths"] as? [Any]) ?? []).compactMap(formsPath) == [[0]], "\(seeded)")
    let control = formsRun(formsLayersScript([formsReadLayers]))
    #expect(((formsPanelReads(control).first?["collapsed_paths"] as? [Any]) ?? []).isEmpty, "\(control)")
}

@Test func formsEachUnrunnableFormIsRefusedByName() {
    if case .failure(let r) = replayForms(formsLayersScript([formsReadLayers], appState: ["collapsed_paths": [] as [Any]])) {
        #expect(r.why.contains("app_state.collapsed_paths is not a ruled form"))
    } else { Issue.record("a top-level app_state key started") }
    if case .failure(let r) = replayForms(formsLayersScript([formsReadLayers], appState: ["panels": [formsLayers: ["no_such_key": 1]]])) {
        #expect(r.why.contains("UndeclaredPanelKey"))
    } else { Issue.record("an undeclared key started") }
    let cases: [([String: Any], String)] = [
        (formsClickRow([9]), "0 row(s)"),
        (formsClickRow([0, 1], ["meta"]), "meta on a panel step"),
        (["panel": formsLayers, "widget": "lp_search_input", "row": [0], "event": "click"], "which no foreach repeats"),
        (["panel": formsLayers, "widget": "lp_name", "event": "click"], "NotAddressable"),
        (["panel": formsLayers, "widget": "lp_name", "at": [0], "event": "click"], "address it by `row`"),
        (["context_menu": "x", "params": [:] as [String: Any]], "must directly follow a row secondary_press"),
    ]
    for (step, needle) in cases {
        let out = formsRun(formsLayersScript([step, formsReadLayers]))
        #expect((formsRefusal(out) ?? "").contains(needle), "\(step): wanted `\(needle)`, got \(out)")
        #expect(formsPanelReads(out).isEmpty, "a refusal ends the replay: \(out)")
    }
}

// MARK: - The S2 text and dropdown forms (TESTING.md §6, row 135)

private func formsNameAt(_ out: [[String: Any]], _ path: [Int]) -> String {
    formsDocElement(formsDocReads(out).last, path).map { "\($0["name"] ?? "nil")" } ?? "no element"
}

/// The rename field of row [0, 1], open: a click, then the double-click that
/// runs `rename_element` (S2's own preamble, SI-4).
private let formsOpenRename01: [[String: Any]] = [
    formsClickRow([0, 1]),
    ["panel": formsLayers, "widget": "lp_name", "row": [0, 1], "event": "double_click"],
]

private func formsEdit(_ event: String, _ value: String?) -> [String: Any] {
    var st: [String: Any] = ["panel": formsLayers, "widget": "lp_name_edit", "row": [0, 1], "event": event]
    if let v = value { st["value"] = v }
    return st
}

/// `input` by id sets the field's text and fires its declared `input` once,
/// with `event.value` the whole text: `lp_search_input` writes the query.
@Test func formsAnInputStepFiresTheFieldsDeclaredInputWithItsValue() {
    let out = formsRun(formsLayersScript([
        ["panel": formsLayers, "widget": "lp_search_input", "event": "input", "value": "line"], formsReadLayers,
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    #expect(formsPanelReads(out).first?["search_query"] as? String == "line", "\(out)")
}

/// A `commit` on a dropdown names the item by its VALUE and picks it, as a
/// person picks it: a toggle item toggles, Alt solos, an action item runs.
@Test func formsADropdownCommitPicksTheItemByValue() {
    func filter(_ steps: [[String: Any]]) -> [String]? {
        let out = formsRun(formsLayersScript(steps + [formsReadLayers]))
        if let why = formsRefusal(out) { Issue.record("refused: \(why)"); return nil }
        return (formsPanelReads(out).last?["type_filter"] as? [Any])?.compactMap { $0 as? String }
    }
    func pick(_ v: String, alt: Bool = false) -> [String: Any] {
        var st: [String: Any] = ["panel": formsLayers, "widget": "lp_filter_button", "event": "commit", "value": v]
        if alt { st["alt"] = true }
        return st
    }
    #expect(filter([pick("circle")]) == ["circle"])
    #expect(filter([pick("circle"), pick("circle")]) == [], "a second toggle unticks")
    #expect(filter([pick("circle"), pick("__all__")]) == [], "All restores the default")
    #expect(filter([pick("circle"), pick("rectangle")]).map(Set.init) == ["circle", "rectangle"])
    #expect(filter([pick("circle"), pick("rectangle", alt: true)]) == ["rectangle"], "Alt solos")
    let bad = formsRun(formsLayersScript([pick("no_such_type"), formsReadLayers]))
    #expect(formsRefusal(bad) != nil, "an item no menu holds is refused: \(bad)")
}

/// A per-row `commit` types the value into the row's field and presses
/// Enter: `lp_name_edit` declares `keydown` Enter → `confirm_rename`.
@Test func formsARowCommitTypesTheValueThenPressesEnter() {
    let out = formsRun(formsLayersScript(formsOpenRename01 + [formsEdit("commit", "Ring"), formsReadLayers, ["read": "document"]]))
    #expect(formsRefusal(out) == nil, "\(out)")
    #expect(formsNameAt(out, [0, 1]) == "Ring", "\(out)")
    #expect(formsPanelReads(out).first?["renaming_element"] is NSNull, "the field closes: \(out)")
}

/// `input` on a field that declares none sets its text and fires nothing
/// (§6); the key that follows goes to that FIELD, so Escape cancels and the
/// typed text never lands, while a blur confirms the typed text.
@Test func formsAnInputOnAFieldWithNoInputSetsItsTextAndTheNextKeyGoesToIt() {
    let esc = formsRun(formsLayersScript(formsOpenRename01 + [formsEdit("input", "Ring"), ["key": "Escape"],
                                                               formsReadLayers, ["read": "document"]]))
    #expect(formsRefusal(esc) == nil, "\(esc)")
    #expect(esc.contains { $0["step"] as? Int == 2 && $0["unchanged"] as? Bool == true }, "the input fires nothing: \(esc)")
    #expect(formsNameAt(esc, [0, 1]) != "Ring", "Escape: \(esc)")
    #expect(formsPanelReads(esc).first?["renaming_element"] is NSNull, "Escape closes the field: \(esc)")

    let blur = formsRun(formsLayersScript(formsOpenRename01 + [formsEdit("input", "Ring"), formsEdit("blur", nil),
                                                                ["read": "document"]]))
    #expect(formsRefusal(blur) == nil, "\(blur)")
    #expect(formsNameAt(blur, [0, 1]) == "Ring", "a blur confirms the typed text: \(blur)")

    // The control: the same blur with no typing confirms the name unchanged.
    let plain = formsRun(formsLayersScript(formsOpenRename01 + [formsEdit("blur", nil), ["read": "document"]]))
    #expect(formsRefusal(plain) == nil, "\(plain)")
    #expect(formsNameAt(plain, [0, 1]) != "Ring", "\(plain)")
}

/// F6 (row 145, TESTING.md section 6): a row step that leaves a field shown on
/// that row (a `text_input` whose `bind.visible` now holds, as the double-click
/// that opens a rename shows `lp_name_edit`) gives that FIELD key focus, so
/// the next key is its `keydown` with its shown text. Enter tells the two
/// routes apart: the field confirms and closes (`confirm_rename`), while the
/// tree's Enter would run `rename_element` again and leave it open. A key the
/// field declares nothing for is refused, never handed to the tree.
@Test func formsARowStepThatShowsAFieldGivesItKeyFocus() {
    let enter = formsRun(formsLayersScript(formsOpenRename01 + [["key": "Enter"], formsReadLayers, ["read": "document"]]))
    #expect(formsRefusal(enter) == nil, "\(enter)")
    #expect(formsPanelReads(enter).first?["renaming_element"] is NSNull, "the field's Enter confirms and closes: \(enter)")
    #expect(formsNameAt(enter, [0, 1]) != "no element", "\(enter)")

    let esc = formsRun(formsLayersScript(formsOpenRename01 + [formsReadLayers, ["key": "Escape"], formsReadLayers]))
    #expect(formsRefusal(esc) == nil, "\(esc)")
    #expect(formsPath(formsPanelReads(esc).first?["renaming_element"] as Any) == [0, 1], "a read keeps the field open: \(esc)")
    #expect(formsPanelReads(esc).last?["renaming_element"] is NSNull, "Escape cancels: \(esc)")

    let arrow = formsRun(formsLayersScript(formsOpenRename01 + [["key": "ArrowDown"], formsReadLayers]))
    #expect(formsRefusal(arrow) == "UnboundFieldKey lp_name_edit: ArrowDown", "\(arrow)")

    // The control: a row step that shows no field (a click selects, a
    // container's double-click isolates) leaves the key with the tree.
    let tree = formsRun(formsLayersScript([formsClickRow([0, 1]), ["key": "Enter"], formsReadLayers]))
    #expect(formsRefusal(tree) == nil, "\(tree)")
    #expect(formsPath(formsPanelReads(tree).first?["renaming_element"] as Any) == [0, 1], "the tree's Enter opens a rename: \(tree)")
    let iso = formsRun(formsLayersScript([
        formsClickRow([0]), ["panel": formsLayers, "widget": "lp_preview", "row": [0], "event": "double_click"],
        ["key": "ArrowDown"], formsReadLayers,
    ]))
    #expect(formsRefusal(iso) == nil, "no field is shown, so the tree takes the arrow: \(iso)")
}

private func formsDrag(_ from: [Int], _ to: [Int], _ zone: String, hover: Int = 0) -> [String: Any] {
    ["panel": formsLayers, "widget": "lp_name", "row": from, "event": "drag",
     "to": ["row": to, "zone": zone], "hover_ms": hover]
}

/// F1 (row 137, TESTING.md section 6): a row drag is the row's three declared
/// events, `drag_start` on the pressed row, then `drag_move` and `drag_end` on
/// the target. `drag_start` selects the pressed row (`layers_panel_select`).
/// Where `drag_move` / `drag_end` declare no action (main and the control
/// today), each reads `unchanged` and the document does not move.
@Test func formsARowDragDeliversTheRowsDeclaredDragEvents() {
    let out = formsRun(formsLayersScript([
        ["read": "document"], formsDrag([0, 0], [0, 2], "into"), formsReadLayers, ["read": "document"],
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    let unchanged = out.filter { $0["step"] as? Int == 1 && $0["unchanged"] as? Bool == true }.count
    #expect(unchanged == 2, "drag_move and drag_end each read unchanged: \(out)")
    #expect(formsPanelReads(out).first.map(formsSelection) == [[0, 0]], "drag_start selects the pressed row: \(out)")
    let docs = formsDocReads(out)
    #expect(docs.count == 2 && formsDocElement(docs[0], [0, 0])?["type"] as? String
            == formsDocElement(docs[1], [0, 0])?["type"] as? String, "nothing moved: \(out)")
}

/// F1c (row 145, spec's SPEC-coll rule): an `into` drag that hovers a
/// COLLAPSED container for 500 ms or more expands it, removing it from
/// `collapsed_paths` before `drag_end` (layers.yaml: "Hovering over a collapsed
/// container for 500ms auto-expands it"). Computed by the runner from that
/// rule, never by a shell's hover tick. Boundary both ways, the zone, and an
/// unrelated collapsed row that must stay.
@Test func formsAnIntoDragHoveringACollapsedContainerExpandsIt() {
    func collapsed(_ zone: String, _ hover: Int, seed: [[Int]] = [[0, 2], [1]]) -> [[Int]]? {
        let out = formsRun(formsLayersScript([formsDrag([0, 0], [0, 2], zone, hover: hover), formsReadLayers],
                                             appState: ["panels": [formsLayers: ["collapsed_paths": seed]]]))
        if let why = formsRefusal(out) { Issue.record("refused: \(why)"); return nil }
        return ((formsPanelReads(out).last?["collapsed_paths"] as? [Any]) ?? []).compactMap { formsPath($0) }
    }
    #expect(collapsed("into", 600) == [[1]], "600 ms expands the target only")
    #expect(collapsed("into", 500) == [[1]], "500 ms is enough (the rule is 'for 500ms')")
    #expect(collapsed("into", 499) == [[0, 2], [1]], "499 ms is not")
    #expect(collapsed("after", 600) == [[0, 2], [1]], "only an `into` hover expands")
    #expect(collapsed("into", 600, seed: [[1]]) == [[1]], "a target already expanded stays so, nothing is added")
}

/// A drag the runner cannot deliver is refused by name, never run without its
/// drop: a malformed `to`, and (the fork's case) a `drag_move` / `drag_end`
/// that declares an action, whose `event.drop_*` this route cannot pass.
@Test func formsARowDragTheRunnerCannotDeliverIsRefusedByName() {
    for (step, needle) in [
        (formsDrag([0, 0], [0, 2], "sideways"), "zone"),
        (["panel": formsLayers, "widget": "lp_name", "row": [0, 0], "event": "drag"] as [String: Any], "`to`"),
        (formsDrag([0, 0], [9], "into"), "0 row(s)"),
    ] {
        let out = formsRun(formsLayersScript([step, formsReadLayers]))
        #expect((formsRefusal(out) ?? "").contains(needle), "\(step): wanted `\(needle)`, got \(out)")
    }
    let acting: [String: Any] = ["event": "drag_end", "action": "move_elements",
                                 "params": ["target_parent": "event.drop_parent"]]
    let quiet: [String: Any] = ["event": "drag_end", "description": "no action"]
    #expect(formsDragEntryRefusal(["behavior": [acting]], event: "drag_end") != nil)
    #expect(formsDragEntryRefusal(["behavior": [quiet]], event: "drag_end") == nil)
    #expect(formsDragEntryRefusal(["behavior": [["event": "drag_move", "effects": [["set": ["x": "1"]]]]]],
                                  event: "drag_move") != nil, "effects count as an action")
}

// MARK: - The S3 panel-menu forms (design section 8 forms 3 and 4, row 139)

private func formsPanelMenuReads(_ out: [[String: Any]]) -> [[[String: Any]]] {
    out.filter { $0["read"] as? String == "panel_menu" }.compactMap { $0["value"] as? [[String: Any]] }
}

/// The Layers panel menu's ACTION items in declared order, from the bundle
/// (never typed here): the population `read: panel_menu` must reproduce.
private func formsLayersMenuActions() -> [String] {
    let menu = (WorkspaceData.load()?.panel(formsLayers)?["menu"] as? [Any]) ?? []
    return menu.compactMap { ($0 as? [String: Any])?["label"] != nil ? (($0 as? [String: Any])?["action"] as? String ?? "") : nil }
}

/// `{"read": "panel_menu", "panel": P}` reads the menu's items in declared
/// order, separators omitted, each exactly `{action, params, enabled,
/// checked}`; `enabled` is the item's `enabled_when` in the menu's context.
@Test func formsReadPanelMenuReadsTheItemsInOrderWithTheirState() {
    let want = formsLayersMenuActions()
    #expect(want.count >= 8 && want.contains("new_group"), "\(want)")
    let out = formsRun(formsLayersScript([
        ["read": "panel_menu", "panel": formsLayers], formsClickRow([0, 1]), ["read": "panel_menu", "panel": formsLayers],
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    let reads = formsPanelMenuReads(out)
    #expect(reads.count == 2, "\(out)")
    #expect(reads.first?.map { $0["action"] as? String ?? "" } == want, "declared order, separators omitted: \(reads)")
    #expect(reads.first?.allSatisfy { Set($0.keys) == ["action", "params", "enabled", "checked"] } == true, "\(reads)")
    func enabled(_ r: [[String: Any]]?, _ a: String) -> Bool? { r?.first { $0["action"] as? String == a }?["enabled"] as? Bool }
    #expect(enabled(reads.first, "new_group") == false, "nothing panel-selected: \(reads)")
    #expect(enabled(reads.last, "new_group") == true, "one row panel-selected: \(reads)")
}

/// `{"panel_menu": P, "action": A}` runs the item whose action is A (and
/// whose literal params equal any the step names), as a person picks it:
/// New Layer adds a layer.
@Test func formsAPanelMenuStepRunsTheMatchedItem() {
    let out = formsRun(formsLayersScript([
        ["read": "document"], ["panel_menu": formsLayers, "action": "new_layer"], ["read": "document"],
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    let layers = formsDocReads(out).compactMap { $0.data(using: .utf8) }
        .compactMap { (try? JSONSerialization.jsonObject(with: $0)) as? [String: Any] }
        .map { ($0["layers"] as? [Any])?.count ?? -1 }
    #expect(layers.count == 2 && layers[1] == layers[0] + 1, "one more layer: \(layers)")
}

/// A panel-menu step that matches no item, or a disabled one, is refused by
/// name and runs nothing.
@Test func formsAPanelMenuStepThatCannotRunIsRefusedByName() {
    for (step, needle) in [
        (["panel_menu": formsLayers, "action": "no_such_action"] as [String: Any], "0 item(s)"),
        (["panel_menu": formsLayers, "action": "new_group"] as [String: Any], "disabled"),
        (["panel_menu": formsLayers, "action": "close_panel", "params": ["panel": "nope"]] as [String: Any], "0 item(s)"),
        (["panel_menu": "no_such_panel", "action": "new_layer"] as [String: Any], "UnknownPanel"),
    ] {
        let out = formsRun(formsLayersScript([step, ["read": "document"]]))
        #expect((formsRefusal(out) ?? "").contains(needle), "\(step): wanted `\(needle)`, got \(out)")
        #expect(formsDocReads(out).isEmpty, "a refusal ends the replay: \(out)")
    }
}

/// `read: panel` reads a declared key where the app HOLDS it: Swift keeps the
/// Layers `isolation_stack` on the model (``modelHeldPanelState``), not in the
/// store, so a store-only reader read `[]` after every isolation (S3 run 1's
/// three isolation scripts, all `[]`). A row double-click on group [0, 2]
/// enters isolation; the read must say so.
@Test func formsReadPanelReadsAModelHeldKeyWhereTheAppHoldsIt() {
    let out = formsRun(formsLayersScript([
        ["panel": formsLayers, "widget": "lp_name", "row": [0, 2], "event": "click"],
        ["panel": formsLayers, "widget": "lp_preview", "row": [0, 2], "event": "double_click"], formsReadLayers,
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    let stack = ((formsPanelReads(out).first?["isolation_stack"] as? [Any]) ?? []).compactMap(formsPath)
    #expect(stack == [[0, 2]], "\(out)")
}

/// Row 210: the DECLARED breadcrumb (layers.yaml `lp_breadcrumb`) must act on
/// the Mac before the native tree's own copy can go (Council Q3.2: the
/// declared widgets are the only ones). Enter isolation by a row double-click,
/// then click the declared chevron.
///
/// It committed and popped nothing until 11-22 (#1057 pinned it as a known
/// issue): `WidgetEvent.scopeLocals` drops the render scope's `panel`, so the
/// action read the STORE's `isolation_stack` (`[]`), never the model's.
@Test func formsTheDeclaredBreadcrumbChevronExitsIsolation() {
    let out = formsRun(formsLayersScript([
        ["panel": formsLayers, "widget": "lp_name", "row": [0, 2], "event": "click"],
        ["panel": formsLayers, "widget": "lp_preview", "row": [0, 2], "event": "double_click"], formsReadLayers,
        ["panel": formsLayers, "widget": "lp_breadcrumb_exit_all", "event": "click"], formsReadLayers,
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    let stacks = formsPanelReads(out).map { (($0["isolation_stack"] as? [Any]) ?? []).compactMap(formsPath) }
    #expect(stacks.first == [[0, 2]], "the double-click entered isolation: \(out)")
    #expect(stacks.last == [], "exited by the declared chevron: \(out)")
}

/// `app_state` seeds a declared key where the app HOLDS it, as `read: panel`
/// reads it there: a seeded Layers `isolation_stack` reaches the Model (spec,
/// 11-15: S3 run 2 read `[]` from a seed of `[[0,2]]`).
@Test func formsAppStateSeedsAModelHeldKeyWhereTheAppHoldsIt() {
    let out = formsRun(formsLayersScript([formsReadLayers],
        appState: ["panels": [formsLayers: ["isolation_stack": [[0, 2]]]]]))
    #expect(formsRefusal(out) == nil, "\(out)")
    let stack = ((formsPanelReads(out).first?["isolation_stack"] as? [Any]) ?? []).compactMap(formsPath)
    #expect(stack == [[0, 2]], "\(out)")
}

// MARK: - G3, the row context menu (design section 8 forms 1 and 2, row 139)

private func formsSecondaryPress(_ row: [Int]) -> [String: Any] {
    ["panel": formsLayers, "widget": "lp_name", "row": row, "event": "secondary_press"]
}

/// The twin of Rust's `a_row_secondary_press_opens_its_context_menu_and_the_picked_item_runs`.
@Test func formsARowSecondaryPressOpensItsContextMenuAndThePickedItemRuns() {
    let out = formsRun(formsLayersScript([
        ["read": "document"], formsClickRow([0, 1]), formsSecondaryPress([0, 1]),
        ["context_menu": "duplicate_layer_selection"], ["read": "document"],
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    let n = formsDocReads(out).compactMap { $0.data(using: .utf8) }
        .compactMap { (try? JSONSerialization.jsonObject(with: $0)) as? [String: Any] }
        .map { (((($0["layers"] as? [Any])?.first as? [String: Any])?["children"]) as? [Any])?.count ?? -1 }
    #expect(n.count == 2 && n[1] == n[0] + 1, "the row was duplicated: \(n) \(out)")

    let iso = formsRun(formsLayersScript([
        formsSecondaryPress([0, 2]), ["context_menu": "enter_isolation_mode"], formsReadLayers,
    ]))
    #expect(formsRefusal(iso) == nil, "\(iso)")
    let stack = ((formsPanelReads(iso).first?["isolation_stack"] as? [Any]) ?? []).compactMap(formsPath)
    #expect(stack == [[0, 2]], "the row is node: \(iso)")
}

/// The twin of Rust's `a_secondary_press_on_an_unselected_row_makes_the_menu_act_on_it`
/// (row 257 D3): the press runs the row's own `secondary_press` first, so the
/// menu's Duplicate copies the RIGHT-CLICKED row, not the old selection.
@Test func formsASecondaryPressOnAnUnselectedRowMakesTheMenuActOnIt() throws {
    let out = formsRun(formsLayersScript([
        ["read": "document"], formsClickRow([0, 1]), formsSecondaryPress([0, 2]),
        ["context_menu": "duplicate_layer_selection"], ["read": "document"],
    ]))
    #expect(formsRefusal(out) == nil, "\(out)")
    let kids: [[NSDictionary]] = formsDocReads(out).compactMap { $0.data(using: .utf8) }
        .compactMap { (try? JSONSerialization.jsonObject(with: $0)) as? [String: Any] }
        .map { ((($0["layers"] as? [Any])?.first as? [String: Any])?["children"] as? [[String: Any]] ?? [])
            .map { c in var c = c; c.removeValue(forKey: "id"); return c as NSDictionary } }
    try #require(kids.count == 2 && kids[0].count >= 3, "\(out)")
    let (before, after) = (kids[0], kids[1])
    #expect(before[1] != before[2], "the fixture's two rows must differ")
    #expect(after.count == before.count + 1, "one element was duplicated")
    #expect(after.filter { $0 == before[2] }.count == 2, "the right-clicked row [0,2] was duplicated")
    #expect(after.filter { $0 == before[1] }.count == 1, "the previously selected row [0,1] was not")
}

/// The twin of Rust's `a_context_menu_step_the_menu_cannot_take_is_refused_by_name`.
@Test func formsAContextMenuStepTheMenuCannotTakeIsRefusedByName() {
    let cases: [([[String: Any]], String)] = [
        ([["context_menu": "duplicate_layer_selection"]], "directly follow"),
        ([formsSecondaryPress([0, 1]), formsReadLayers, ["context_menu": "duplicate_layer_selection"]], "directly follow"),
        ([formsSecondaryPress([0, 1]), ["context_menu": "open_layer_options", "params": ["mode": "edit"]]], "Disabled"),
        ([formsSecondaryPress([1]), ["context_menu": "open_layer_options", "params": ["mode": "nope"]]], "0 item(s)"),
        ([formsSecondaryPress([1]), ["context_menu": "no_such_action"]], "0 item(s)"),
    ]
    for (steps, needle) in cases {
        let out = formsRun(formsLayersScript(steps + [["read": "document"]]))
        #expect((formsRefusal(out) ?? "").contains(needle), "\(steps): wanted `\(needle)`, got \(out)")
        #expect(formsDocReads(out).isEmpty, "a refusal ends the replay: \(out)")
    }
}

/// THE M3 DOOR, Swift's twin of Rust's `forms_replay_of_a_named_script_directory`:
/// `JAS_FORMS_DIR=<dir>` replays every `*.json` there that is not an
/// `.expected.json` and writes the read-backs to `JAS_FORMS_OUT` (default
/// `<dir>/forms-readbacks-swift.json`), stamped with `JAS_FORMS_SHA`. Without
/// `JAS_FORMS_DIR` it does nothing. A settling day runs it; it is not a gate.
@Test func formsReplayOfANamedScriptDirectory() throws {
    let env = ProcessInfo.processInfo.environment
    guard let dir = env["JAS_FORMS_DIR"] else { return }
    let names = try FileManager.default.contentsOfDirectory(atPath: dir)
        .filter { $0.hasSuffix(".json") && !$0.hasSuffix(".expected.json") && !$0.hasPrefix("forms-readbacks") }
        .sorted()
    #expect(!names.isEmpty, "JAS_FORMS_DIR=\(dir) holds no script")
    var all: [String: Any] = [:]
    for n in names {
        let data = try Data(contentsOf: URL(fileURLWithPath: "\(dir)/\(n)"))
        let script = try JSONSerialization.jsonObject(with: data) as! [String: Any]
        switch replayForms(script) {
        case .success(let out): all[n] = out
        case .failure(let r): all[n] = ["not_started": r.why]
        }
    }
    let doc: [String: Any] = ["control-sha": env["JAS_FORMS_SHA"] ?? "UNNAMED", "scripts": all]
    let out = env["JAS_FORMS_OUT"] ?? "\(dir)/forms-readbacks-swift.json"
    try JSONSerialization.data(withJSONObject: doc, options: [.prettyPrinted, .sortedKeys])
        .write(to: URL(fileURLWithPath: out))
}

/// Row 119's other side, Rust's `a_panel_key_no_row_binds_is_refused_by_name_and_runs_nothing`
/// and `a_command_chord_no_panel_row_binds_falls_through_to_the_menubar_route`:
/// an UNMODIFIED key no row binds is still refused by name (`A` alone is a tool
/// letter, the canvas's), and an unbound command chord with no menubar binding
/// is the key route's own refusal, not the panel's.
@Test func formsAnUnmodifiedUnboundPanelKeyIsStillRefused() {
    let eye: [String: Any] = ["panel": formsLayers, "widget": "lp_eye", "row": [1, 0], "event": "click"]
    let plain = formsRun(formsLayersScript([eye, ["key": "A"]]))
    #expect(formsRefusal(plain)?.hasPrefix("UnboundPanelKey") == true, "A alone: \(formsRefusal(plain) ?? "not refused")")
    let unbound = formsRun(formsLayersScript([eye, ["key": "J", "meta": true]]))
    #expect(formsRefusal(unbound) == "KeyUnhandled J", "Cmd+J: \(formsRefusal(unbound) ?? "not refused")")
}

/// The forms runner's twin of Rust `the_forms_replay_delivers_a_double_click_step`
/// (flask's §757 wired `replay_forms`): G11's script, press, release, press,
/// release, `double_click` on complex_document.svg's group `[0, 2]`, then a
/// click, read back, selects `[0, 2, 0]`; the CONTROL without the double
/// selects `[0, 2]`. The point is the group's line's midpoint, from the fixture.
/// Row 119 (STATUS-jas; the recommendation of row 76, bus 11-12 15:38): a key
/// no focused panel binds FALLS THROUGH to the menubar's shortcut, so S1's
/// `layers.eye_undo` (Ctrl+Z with the Layers tree focused after an eye click)
/// undoes the click, as the web app does through its panel door (measured
/// 11-13 on main 4abab25a). RED by design until the key law changes, and NOT
/// merged before the Mac reading lands (it may refuse, which would change the
/// recommendation). Its expectation is a relation inside one run, never a
/// typed document: the last read equals the read taken before the click.
@Test func formsAnUnboundPanelKeyFallsThroughToTheMenubarShortcut() {
    let eye: [String: Any] = ["panel": formsLayers, "widget": "lp_eye", "row": [1, 0], "event": "click"]
    let out = formsRun(formsLayersScript([["read": "document"], eye, ["read": "document"],
                                          ["key": "Z", "ctrl": true], ["read": "document"]]))
    #expect(formsRefusal(out) == nil, "Ctrl+Z on the focused tree was refused: \(formsRefusal(out) ?? "")")
    let docs = formsDocReads(out)
    guard docs.count == 3 else {
        Issue.record("expected three document reads, got \(docs.count): \(out)")
        return
    }
    #expect(docs[1] != docs[0], "the eye click changed nothing, so this arm cannot tell an undo from a no-op")
    #expect(docs[2] == docs[0], "Ctrl+Z did not undo the eye click")
}

@Test func formsReplayDeliversADoubleClickStep() throws {
    let probe = svgToDocument(readFixture("svg/complex_document.svg"))
    guard case .group(let g) = probe.getElement([0, 2]), case .line(let ln) = g.children[0] else {
        Issue.record("complex_document.svg no longer has a group holding a line at [0, 2]")
        return
    }
    let x = (ln.x1 + ln.x2) / 2, y = (ln.y1 + ln.y2) / 2
    func selected(_ double: Bool) -> [[Int]]? {
        func click(_ k: String) -> [String: Any] { ["kind": k, "x": x, "y": y] }
        var steps = [click("press"), click("release"), click("press"), click("release")]
        if double { steps.append(click("double_click")) }
        steps += [click("press"), click("release"), ["read": "document"]]
        switch replayForms(["item": "g11", "setup_svg": "complex_document.svg", "tool": "selection",
                            "app_state": [String: Any](), "steps": steps]) {
        case .failure(let r):
            Issue.record("forms replay refused: \(r.why)"); return nil
        case .success(let out):
            if let why = formsRefusal(out) { Issue.record("forms replay refused: \(why)"); return nil }
            guard let text = formsDocReads(out).last,
                  let v = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any] else {
                Issue.record("no document read"); return nil
            }
            return ((v["selection"] as? [[String: Any]]) ?? []).compactMap { ($0["path"] as? [Any])?.compactMap { ($0 as? NSNumber)?.intValue } }
        }
    }
    #expect(selected(true) == [[0, 2, 0]], "isolated: the click selects the child")
    #expect(selected(false) == [[0, 2]], "no double: the click selects the group")
}

/// Row 345, Rust's `the_forms_replay_delivers_alt_on_a_panel_step_addressed_by_id`:
/// the shipped union script's marquee over overlapping_rects.svg, then the
/// Boolean panel's Union button addressed by id (no `row`), with or without
/// `alt`. boolean.yaml branches the click on `event.alt`: Alt makes a live
/// compound shape, a plain click the destructive union. The id route dropped
/// the step's modifiers and refused nothing (desk AJC: the control's Alt-click
/// scripts ran as plain clicks).
@Test func formsReplayDeliversAltOnAPanelStepAddressedById() throws {
    func kinds(_ alt: Bool) -> [[String?]]? {
        var click: [String: Any] = ["panel": "boolean_panel_content", "widget": "boolean_union_button", "event": "click"]
        if alt { click["alt"] = true }
        let steps: [[String: Any]] = [["kind": "press", "x": 118, "y": 118],
                                      ["kind": "move", "x": 2, "y": 2, "dragging": true],
                                      ["kind": "release", "x": 2, "y": 2], click, ["read": "document"]]
        switch replayForms(["item": "row345.alt_union", "setup_svg": "overlapping_rects.svg", "tool": "selection",
                            "app_state": [String: Any](), "steps": steps]) {
        case .failure(let r):
            Issue.record("forms replay refused: \(r.why)"); return nil
        case .success(let out):
            if let why = formsRefusal(out) { Issue.record("forms replay refused: \(why)"); return nil }
            guard let text = formsDocReads(out).last,
                  let v = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
                  let layer = (v["layers"] as? [[String: Any]])?.first else {
                Issue.record("no document read with a layer"); return nil
            }
            return ((layer["children"] as? [[String: Any]]) ?? []).map { [$0["type"] as? String, $0["operation"] as? String] }
        }
    }
    #expect(kinds(true) == [["live", "union"]], "Alt makes a live union")
    #expect(kinds(false) == [["polygon", nil]], "a plain click makes the destructive union")
}

// ── The dialog step (row 275, docs/TESTING.md section 6), Rust's arms' twins ──

private let formsArtboards = "artboards_panel_content"

/// Artboard Options opened by the person's route (the Artboards panel menu on
/// the seeded panel-selected artboard), `mid` inside the open dialog, then OK.
private func formsArtboardOptionsScript(_ mid: [[String: Any]]) -> [String: Any] {
    let steps: [[String: Any]] = [["read": "document"],
                                  ["panel_menu": formsArtboards, "action": "open_artboard_options"],
                                  ["read": "dialog"]]
        + mid
        + [["dialog": "artboard_options", "widget": "ao_ok", "event": "click"], ["read": "dialog"], ["read": "document"]]
    return ["item": "forms.dialog", "setup_svg": "paragraph_justified.svg", "tool": "selection",
            "app_state": ["panels": [formsArtboards: ["artboards_panel_selection": ["zs8ap4x3"]]]], "steps": steps]
}

/// The `read: dialog` values in order, `"null"` for none open.
private func formsDialogReads(_ out: [[String: Any]]) -> [String] {
    out.filter { $0["read"] as? String == "dialog" }.map { ($0["value"] as? String) ?? "null" }
}

/// Artboard `zs8ap4x3` at each document read, in order.
private func formsArtboard(_ out: [[String: Any]]) -> [[String: Any]] {
    formsDocReads(out).compactMap { $0.data(using: .utf8) }
        .compactMap { (try? JSONSerialization.jsonObject(with: $0)) as? [String: Any] }
        .map { (($0["artboards"] as? [[String: Any]]) ?? []).first { $0["id"] as? String == "zs8ap4x3" } ?? [:] }
}

/// The fill select's `white`: the colour the dialog's own bind maps to it.
private func formsWhiteFromTheSpec() -> String {
    let spec = WorkspaceData.load()!.dialog("artboard_options")!
    let node = formsFindWidget(spec["content"], "ao_fill_dropdown")!
    let bind = (node["bind"] as! [String: Any])["value"] as! String
    let head = bind.components(separatedBy: "then 'white'")[0]
    return head.components(separatedBy: "== ").last!.trimmingCharacters(in: .whitespaces)
}

/// The A4 preset's size, from its own option label `A4 (W × H)`.
private func formsA4FromTheSpec() -> (Double, Double) {
    let spec = WorkspaceData.load()!.dialog("artboard_options")!
    let node = formsFindWidget(spec["content"], "ao_preset")!
    let label = ((node["options"] as! [[String: Any]]).first { $0["value"] as? String == "a4" }!)["label"] as! String
    let inner = label.split(separator: "(")[1].split(separator: ")")[0]
    let parts = inner.components(separatedBy: "×").map { Double($0.trimmingCharacters(in: .whitespaces))! }
    return (parts[0], parts[1])
}

private func formsFindWidget(_ node: Any?, _ id: String) -> [String: Any]? {
    if let d = node as? [String: Any] {
        if d["id"] as? String == id { return d }
        for v in d.values { if let hit = formsFindWidget(v, id) { return hit } }
    } else if let a = node as? [Any] {
        for v in a { if let hit = formsFindWidget(v, id) { return hit } }
    }
    return nil
}

@Test func formsADialogStepCommitsTheFillSelectAndOkAppliesIt() {
    let out = formsRun(formsArtboardOptionsScript([
        ["dialog": "artboard_options", "widget": "ao_fill_dropdown", "event": "commit", "value": "white"]]))
    #expect(formsRefusal(out) == nil, "\(out)")
    #expect(formsDialogReads(out) == ["artboard_options", "null"], "\(out)")
    let fills = formsArtboard(out).map { "\($0["fill"] ?? "nil")" }
    let white = formsWhiteFromTheSpec()
    #expect(white == "#ffffff", "the bind's white literal moved: \(white)")
    #expect(fills.count == 2 && fills[0] != white, "the setup must not already be white: \(fills)")
    #expect(fills.count == 2 && fills[1] == white, "OK after the pick: \(fills)")
}

/// The control: the same route and OK with no pick leaves the fill.
@Test func formsTheSameRouteWithoutThePickLeavesTheFill() {
    let out = formsRun(formsArtboardOptionsScript([]))
    #expect(formsRefusal(out) == nil, "\(out)")
    #expect(formsDialogReads(out) == ["artboard_options", "null"], "\(out)")
    let fills = formsArtboard(out).map { "\($0["fill"] ?? "nil")" }
    #expect(fills.count == 2 && fills[0] == fills[1], "\(fills)")
}

@Test func formsADialogStepThatCannotAddressIsRefusedByName() {
    let other = formsRun(formsArtboardOptionsScript([
        ["dialog": "rotate_options", "widget": "ao_fill_dropdown", "event": "commit", "value": "white"]]))
    let why = formsRefusal(other) ?? ""
    #expect(why.contains("rotate_options") && why.contains("artboard_options"), "\(why)")
    let missing = formsRun(formsArtboardOptionsScript([["dialog": "artboard_options", "widget": "no_such_widget", "event": "click"]]))
    #expect((formsRefusal(missing) ?? "").contains("no_such_widget"), "\(missing)")
    let none = formsRun(["item": "forms.dialog", "setup_svg": "paragraph_justified.svg", "tool": "selection",
                         "steps": [["dialog": "artboard_options", "widget": "ao_ok", "event": "click"], ["read": "document"]]])
    #expect((formsRefusal(none) ?? "").contains("no dialog is open"), "\(none)")
}

/// PANELS.md, *The Align panel*: one shape is enough for the align buttons when
/// the artboard (120 by 90 pt here) is the reference, and not when the selection is.
/// Rust's `one_shape_is_put_in_the_middle_of_its_artboard` is the same.
@Test func oneShapeIsPutInTheMiddleOfItsArtboard() throws {
    func run(_ first: String) -> [[String: Any]] {
        let clicks = [first, "align_horizontal_center_button", "align_vertical_center_button"]
            .map { ["panel": "align_panel_content", "widget": $0, "event": "click"] as [String: Any] }
        return formsRun(["item": "t", "setup_svg": "three_rects.svg", "tool": "selection", "app_state": [String: Any](),
                         "steps": [["kind": "press", "x": 90, "y": 70], ["kind": "release", "x": 90, "y": 70]]
                             + clicks + [["read": "document"]]])
    }
    let out = run("align_to_artboard_button")
    #expect(formsRefusal(out) == nil, "\(out)")
    let read = try #require(formsDocReads(out).last)
    let doc = try #require(try JSONSerialization.jsonObject(with: Data(read.utf8)) as? [String: Any])
    let rects = try #require((doc["layers"] as? [[String: Any]])?.first?["children"] as? [[String: Any]])
    #expect(rects.map { [$0["x"] as? Double, $0["y"] as? Double] } == [[0, 0], [22.5, 11.25], [45, 30]])
    // The selection is the reference that the panel begins with.
    #expect(formsRefusal(run("align_horizontal_center_button")) != nil)
}

/// The two Artboard Options dialog scripts (admitted from the proposed
/// directory in row 284) replay to their outcome. Rust's
/// `the_artboard_options_dialog_scripts_replay_to_their_outcome` pins the same
/// paths; the proposed directory is pinned EMPTY, so a script proposed there
/// later reds this arm until it is given one.
@Test func formsTheArtboardOptionsDialogScriptsReplayToTheirOutcome() throws {
    let admitted = [
        "input_scripts/artboard_options.fill_white.json",
        "input_scripts/artboard_options.preset_a4.json",
    ]
    let dir = (fixturesPath() as NSString).appendingPathComponent("input_scripts_proposed")
    // An empty directory is not in git, so absent reads as empty.
    let onDisk = ((try? FileManager.default.contentsOfDirectory(atPath: dir)) ?? [])
        .filter { $0.hasSuffix(".json") && !$0.hasSuffix(".expected.json") }
    #expect(onDisk.isEmpty, "a proposed script appeared: give it its arm (\(onDisk))")
    for n in admitted {
        let script = try JSONSerialization.jsonObject(with: readFixture(n).data(using: .utf8)!) as! [String: Any]
        let out = formsRun(script)
        #expect(formsRefusal(out) == nil, "\(n): \(out)")
        #expect(formsDialogReads(out) == ["artboard_options", "null"], "\(n): \(out)")
        // The script's own expectations (docs/TESTING.md section 6): one
        // expected_dialog entry per dialog read, in order, and the document
        // read byte for byte equal to its golden, which Rust's replay also pins.
        let wantDialogs = ((script["expected_dialog"] as? [Any]) ?? []).map { ($0 as? String) ?? "null" }
        #expect(wantDialogs == formsDialogReads(out), "\(n): expected_dialog \(wantDialogs)")
        let golden = (script["expected_json"] as? String) ?? "(no expected_json)"
        let want = readFixture("input_scripts/\(golden)").trimmingCharacters(in: .whitespacesAndNewlines)
        #expect(formsDocReads(out).last == want, "\(n): the document read is not \(golden)")
        let ab = formsArtboard(out).last ?? [:]
        if n.contains("fill_white") {
            #expect("\(ab["fill"] ?? "nil")" == formsWhiteFromTheSpec(), "\(n): \(ab)")
        } else {
            let (w, h) = formsA4FromTheSpec()
            #expect((ab["width"] as? Double, ab["height"] as? Double) == (w, h), "\(n): \(ab)")
        }
    }
}


// Row 281 (TESTING.md section 6): `at` names a widget inside a generic
// `foreach` repeat by each enclosing repeat's iteration index, outermost first.
// Mirrors Rust's an_at_step_clicks_the_widget_of_the_iteration_it_names: on a
// two-artboard document (the panel menu's New Artboard mints the second), a
// click on `ap_name` at [i] selects artboard i, and [0] and [1] differ.
private func formsArtboardsAtScript(_ steps: [[String: Any]]) -> [String: Any] {
    var all: [[String: Any]] = [["panel_menu": formsArtboards, "action": "new_artboard"], ["read": "document"]]
    all.append(contentsOf: steps)
    all.append(["read": "panel", "panel": formsArtboards])
    return ["item": "forms.at", "setup_svg": "paragraph_justified.svg", "tool": "selection", "steps": all]
}

private func formsArtboardIds(_ out: [[String: Any]]) -> [String] {
    guard let doc = formsDocReads(out).first, let d = doc.data(using: .utf8),
          let obj = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any],
          let abs = obj["artboards"] as? [[String: Any]] else { return [] }
    return abs.compactMap { $0["id"] as? String }
}

@Test func formsAnAtStepClicksTheWidgetOfTheIterationItNames() {
    var picked: [[String]] = []
    for i in [0, 1] {
        let out = formsRun(formsArtboardsAtScript([["panel": formsArtboards, "widget": "ap_name", "at": [i], "event": "click"]]))
        #expect(formsRefusal(out) == nil, "at [\(i)]: \(out)")
        let ids = formsArtboardIds(out)
        #expect(ids.count == 2, "the setup holds two artboards: \(ids)")
        let sel = (formsPanelReads(out).last?["artboards_panel_selection"] as? [String]) ?? []
        #expect(ids.count == 2 && sel == [ids[i]], "at [\(i)] selects artboard \(i): \(out)")
        picked.append(sel)
    }
    #expect(picked.count == 2 && picked[0] != picked[1], "[0] and [1] must address different rows")
}

@Test func formsAnAtStepIsRefusedByNameWhereItCannotAddressOneWidget() {
    let cases: [([String: Any], String)] = [
        (["panel": formsArtboards, "widget": "ap_name", "at": [5], "event": "click"], "past the 2 row(s)"),
        (["panel": formsArtboards, "widget": "ap_name", "at": [0, 0], "event": "click"], "names 2 index(es)"),
        (["panel": formsArtboards, "widget": "ap_name", "at": [0], "row": [0], "event": "click"], "not both"),
        (["panel": formsArtboards, "widget": "ap_name", "at": [0], "event": "secondary_press"], "`at` on a secondary_press"),
        (["panel": formsArtboards, "widget": "ap_name", "at": "x", "event": "click"], "is not a list of indices"),
    ]
    for (step, needle) in cases {
        let why = formsRefusal(formsRun(formsArtboardsAtScript([step]))) ?? ""
        #expect(why.contains(needle), "\(step): refused \(why), want \(needle)")
    }
}

// MARK: - Every action-corpus transaction is named (row 415)

/// OP_LOG.md §9: every production transaction is named. A transaction OPENED
/// inside an action's batch takes the action's name by ANY bracket
/// (`editDocument`, `withTxn`, a direct `beginTxn`), so no case of the action
/// corpus journals an anonymous transaction. Before row 415 the stroke setters
/// (`set_stroke_cap`, `set_stroke_join`, `toggle_dashed_line`,
/// `set_stroke_align`, `set_arrow_align`, the profile set / flip / reset)
/// journaled `name: nil`: their apply brackets with `withTxn`, which never read
/// `batchActionName`; only `editDocument` did.
///
/// Floors measured 2026-12-03 on main 011a2b93: 233 cases, 161 journaled
/// transactions. A floor is a minimum: the corpus grows.
@Test func everyActionCorpusTransactionIsNamed() {
    var cases = 0, txns = 0
    var unnamed: [String] = []
    for fixture in actionFixtures {
        let raw = readFixture("actions/\(fixture)")
        guard let data = raw.data(using: .utf8),
              let cs = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]]
        else { Issue.record("unreadable action fixture \(fixture)"); continue }
        for tc in cs {
            cases += 1
            let name = tc["name"] as? String ?? "?"
            for t in runActionModel(tc).journal {
                txns += 1
                if (t.name ?? "").isEmpty { unnamed.append("\(fixture)/\(name)") }
            }
        }
    }
    #expect(cases >= 233, "the action corpus ran \(cases) cases")
    #expect(txns >= 161, "the action corpus journaled \(txns) transactions")
    #expect(unnamed.isEmpty, "\(unnamed.count) anonymous transactions: \(unnamed)")
    print("ROW415-NAMED cases=\(cases) txns=\(txns) unnamed=\(unnamed.count)")
}
