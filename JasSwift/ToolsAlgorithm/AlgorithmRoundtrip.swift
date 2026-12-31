/// CLI tool for cross-language algorithm testing.
///
/// Usage:
///   AlgorithmRoundtrip <algorithm> <fixture.json>

import Foundation
import JasLib

let args = CommandLine.arguments
guard args.count >= 3 else {
    fputs("Usage: \(args[0]) <algorithm> <fixture.json>\n", stderr)
    exit(1)
}

let algo = args[1]
let path = args[2]

guard let data = FileManager.default.contents(atPath: path),
      let jsonStr = String(data: data, encoding: .utf8) else {
    fputs("Failed to read: \(path)\n", stderr)
    exit(1)
}

guard let fixture = try? JSONSerialization.jsonObject(with: Data(jsonStr.utf8)) else {
    fputs("Failed to parse JSON\n", stderr)
    exit(1)
}

// Support both formats: flat array (legacy hit_test.json) and envelope
let vectors: [[String: Any]]
if let arr = fixture as? [[String: Any]] {
    vectors = arr
} else if let obj = fixture as? [String: Any],
          let arr = obj["vectors"] as? [[String: Any]] {
    vectors = arr
} else {
    fputs("Expected 'vectors' array in fixture\n", stderr)
    exit(1)
}

// Filter out skipped vectors
let activeVectors = vectors.filter { !($0["_skip"] as? Bool ?? false) }

let results: [[String: Any]]
switch algo {
case "measure":           results = runMeasure(activeVectors)
case "element_bounds":    results = runElementBounds(activeVectors)
case "element_evaluated_bounds": results = runElementEvaluatedBounds(activeVectors)
case "flatten":           results = runFlatten(activeVectors)
case "art_flatten":       results = runArtFlatten(activeVectors)
case "calligraphic_outline": results = runCalligraphicOutline(activeVectors)
case "offset_path":       results = runOffsetPath(activeVectors)
case "paste_translate":   results = runPasteTranslate(activeVectors)
case "arrow_trim":        results = runArrowTrim(activeVectors)
case "gradient_remap":    results = runGradientRemap(activeVectors)
case "length":            results = runLength(activeVectors)
case "color_convert":     results = runColorConvert(activeVectors)
case "number_commit":     results = runNumberCommit(activeVectors)
case "color_bar":         results = runColorBar(activeVectors)
case "hit_test":          results = runHitTest(activeVectors)
case "path_project":      results = runPathProject(activeVectors)
case "boolean":           results = runBoolean(activeVectors)
case "boolean_normalize": results = runBooleanNormalize(activeVectors)
case "polygon_metrics":   results = runPolygonMetrics(activeVectors)
case "fit_curve":         results = runFitCurve(activeVectors)
case "shape_recognize":   results = runShapeRecognize(activeVectors)
case "planar":            results = runPlanar(activeVectors)
case "arrangement":       results = runArrangement(activeVectors)
case "transform_apply":   results = runTransformApply(activeVectors)
case "paragraph_markers": results = runParagraphMarkers(activeVectors)
case "hyphenator":        results = runHyphenator(activeVectors)
case "simplify":          results = runSimplify(activeVectors)
case "dash_renderer":     results = runDashRenderer(activeVectors)
case "art_along_path":    results = runArtAlongPath(activeVectors)
case "pattern_along_path": results = runPatternAlongPath(activeVectors)
case "bristle_stroke":    results = runBristleStroke(activeVectors)
case "text_layout":       results = runTextLayout(activeVectors)
case "text_layout_paragraph": results = runTextLayoutParagraph(activeVectors)
case "path_text_layout":  results = runPathTextLayout(activeVectors)
case "align":             results = runAlign(activeVectors)
default:
    fputs("Unknown algorithm: \(algo)\n", stderr)
    exit(1)
}

let jsonData = try! JSONSerialization.data(withJSONObject: results,
                                            options: [.sortedKeys])
print(String(data: jsonData, encoding: .utf8)!, terminator: "")

// MARK: - Element Bounds

func runElementBounds(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let elemJson = tc["element"]!
        let elem = parseElement(elemJson)
        let b = elem.bounds
        return ["name": name, "result": [b.x, b.y, b.width, b.height]]
    }
}

// MARK: - Element Evaluated Bounds (transform-aware bbox, DOCUMENT space)

/// Each vector is one element placed as the single child of one layer, so the
/// gated path is `[0, 0]`: the element's own `transform` is folded first, then
/// the layer's `layer_transform` as the sole ancestor. Building the document
/// here (rather than shipping a whole document per vector) keeps the fixture
/// readable; the geometry under test is entirely inside the port function.
func runElementEvaluatedBounds(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let elem = parseElement(tc["element"]!)
        let layerTransform = parseTestJsonTransform(tc["layer_transform"])
        // Row 425: a vector may carry `symbols`, the document's master store,
        // so a placed instance resolves to the master it names.
        let symbols = (tc["symbols"] as? [Any] ?? []).map { parseElement($0) }
        let doc = Document(layers: [Layer(name: "Layer", children: [elem],
                                         transform: layerTransform)],
                           symbols: symbols)
        guard let b = elementEvaluatedBBox(doc, [0, 0]) else {
            return ["name": name, "result": NSNull()]
        }
        return ["name": name, "result": [b.x, b.y, b.width, b.height]]
    }
}

// MARK: - Flatten (path commands -> polyline; exercises multi-subpath close)

func runFlatten(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let elem = parseElement(tc["element"]!)
        var d: [PathCommand] = []
        if case .path(let p) = elem { d = p.d }
        // `rings` is what a boolean reads: one ring for each piece.
        if tc["function"] as? String == "rings" {
            return ["name": name, "result": flattenPathToRings(d).map { $0.map { [$0.0, $0.1] } }]
        }
        let pts = flattenPathCommands(d)
        let result = pts.map { [$0.0, $0.1] }
        return ["name": name, "result": result]
    }
}

// MARK: - Art Flatten (first-subpath flattener behind art-along-path,
//         pattern-along-path and the bristle brush)
//
// A separate verb from `flatten` on purpose: `flattenArtPath` is not a wrapper
// over `flattenPathCommands`. It walks the first subpath only, dedupes
// coincident vertices, and samples curves at its own step counts. It had no
// corpus family at all, which is how a leading-ClosePath bail-out survived in
// BOTH ports at once (S-4).

func runArtFlatten(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let elem = parseElement(tc["element"]!)
        var d: [PathCommand] = []
        if case .path(let p) = elem { d = p.d }
        let pts = flattenArtPath(d)
        let result = pts.map { [$0.0, $0.1] }
        return ["name": name, "result": result]
    }
}

// MARK: - Calligraphic Outline (the Calligraphic brush's variable-width outline)
//
// Driven for the same reason as `art_flatten`: its private stroke sampler is a
// FOURTH first-subpath walker, with its own step counts and its own
// accumulator, and it carried the same leading-ClosePath bail-out in both
// ports. Gated at the public function rather than at the sampler so the family
// asserts what the artist sees (the ribbon), not an internal.

func runCalligraphicOutline(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let elem = parseElement(tc["element"]!)
        var d: [PathCommand] = []
        if case .path(let p) = elem { d = p.d }
        let b = tc["brush"] as? [String: Any] ?? [:]
        let brush = CalligraphicBrush(angle: (b["angle"] as? NSNumber)?.doubleValue ?? 0,
                                      roundness: (b["roundness"] as? NSNumber)?.doubleValue ?? 100,
                                      size: (b["size"] as? NSNumber)?.doubleValue ?? 1)
        let pts = calligraphicOutline(d, brush)
        let result = pts.map { [$0.0, $0.1] }
        return ["name": name, "result": result]
    }
}

// MARK: - Offset Path (the WIDTH TOOL's variable-width stroke outline)
//
// The last unreachable family of the Phase-3 plumbing pass, and it was
// unreachable for a reason worth naming: `offset_path` produced no values at
// all. In Rust it was 299 lines of `web_sys::CanvasRenderingContext2d` calls
// gated behind `web`; here it was CGContext calls. Either way the rails and
// the caps existed only as side effects on a raster surface, so nothing could
// serialise them, nothing could compare them, and the two ports' agreement
// about a variable-width stroke rested on the two files having been typed to
// look alike.
//
// The verb reports `pieces`, an outline for each piece of the path that has a
// length (one for a line), and in each:
//   * `polygon` -- the closed outline the renderer fills, flattened at the
//     vector's own `arc_steps`. Faithful: it carries the duplicate vertex a
//     `move` leaves behind and any chord between a rail and the point a cap
//     arc actually begins at, because both are edges of the filled shape.
//   * `start_cap` / `end_cap` -- the caps PARAMETRICALLY, so a cap defect is
//     legible as an angle rather than only as a moved point, and so the sweep
//     direction is a compared VALUE instead of a platform flag nobody outside
//     the drawing code ever saw.
// and beside them:
//   * `default_arc_steps` -- the production constant, which is not otherwise
//     on the wire.
//
// SCOPE, stated where it reports: this gates the OUTLINE. It does not gate
// the fill (colour, alpha, winding rule) and it does not gate the platform
// call that consumes the polygon.

func runOffsetPath(_ vectors: [[String: Any]]) -> [[String: Any]] {
    func capJson(_ c: StrokeCap) -> [String: Any] {
        switch c {
        case .butt:
            return ["kind": "butt"]
        case .round(let cx, let cy, let r, let a0, let a1, let decreasing):
            return ["kind": "round", "cx": cx, "cy": cy, "r": r,
                    "a0": a0, "a1": a1, "decreasing": decreasing]
        case .square(let ext, let ux, let uy):
            return ["kind": "square", "ext": ext, "ux": ux, "uy": uy]
        }
    }

    return vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let widthPoints: [StrokeWidthPoint] =
            (tc["width_points"] as? [[String: Any]] ?? []).map { p in
                StrokeWidthPoint(
                    t: (p["t"] as? NSNumber)?.doubleValue ?? 0,
                    widthLeft: (p["width_left"] as? NSNumber)?.doubleValue ?? 0,
                    widthRight: (p["width_right"] as? NSNumber)?.doubleValue ?? 0)
            }
        let linecap: LineCap
        switch tc["linecap"] as? String ?? "butt" {
        case "round":  linecap = .round
        case "square": linecap = .square
        default:       linecap = .butt
        }
        let arcSteps = (tc["arc_steps"] as? NSNumber)?.intValue ?? capArcSteps

        let elem = parseElement(tc["element"]!)
        let outlines: [StrokeOutline]
        switch elem {
        case .line(let l):
            outlines = [variableWidthOutlineLine(x1: l.x1, y1: l.y1, x2: l.x2, y2: l.y2,
                                                 widthPoints: widthPoints,
                                                 linecap: linecap)]
        case .path(let p):
            outlines = variableWidthOutlines(p.d, widthPoints: widthPoints,
                                             linecap: linecap)
        default:
            outlines = []
        }
        let pieces: [[String: Any]] = outlines.map { o in
            ["polygon": flattenOutline(o, arcSteps: arcSteps).map { [$0.x, $0.y] },
             "start_cap": capJson(o.startCap),
             "end_cap": capJson(o.endCap)]
        }
        return ["name": name, "result": [
            "pieces": pieces,
            "default_arc_steps": capArcSteps,
        ] as [String: Any]]
    }
}

// MARK: - Paste Translate (the offset a PASTE applies to each pasted element)
//
// `workspace/actions.yaml` §paste: "offset 24 points down and to the right from
// the original position", against `paste_in_place`'s explicit "no offset". Both
// ports implement that by translating each pasted element, and until this family
// NOTHING watched it: `opApply` has no paste verb in either port and no corpus
// vector pastes anything.
//
// This verb deliberately calls the function the PASTE PATH calls, not the
// tidiest one available: `EditClipboard.translateElement` (invoked by
// `pasteClipboard`), whose Rust counterpart is `translate_element` at both paste
// sites in workspace/clipboard.rs. Pointing it at `Element.translated` instead
// would be a decoy — that function was already correct while the paste path was
// not.
//
// SCOPE, stated: this gates the per-element transform a paste applies. The rest
// of the paste FLOW is still ungated and still divergent (Rust appends to the
// selected layer; Swift merges by layer name) — see the manifest's
// `paste-offset-compound-divergence` row.

func runPasteTranslate(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let elem = parseElement(tc["element"]!)
        let dx = (tc["dx"] as? NSNumber)?.doubleValue ?? 0
        let dy = (tc["dy"] as? NSNumber)?.doubleValue ?? 0
        let moved = EditClipboard.translateElement(elem, dx: dx, dy: dy)
        // Serialized through the SHARED document writer so the comparison sees
        // every field, not only the coordinates: this helper's group/layer arms
        // also dropped name, id, visibility, blend mode and mask, which a
        // coordinate-only result would miss.
        // The writer's CANONICAL STRING, not a re-parsed object: round-tripping
        // it through a JSON library normalises `1.0` to `1` in one port and not
        // the other, which would have been a harness divergence wearing the
        // costume of a port divergence. This is the same comparison the
        // operations corpus makes.
        let doc = Document(layers: [Layer(name: "L0", children: [moved])])
        return ["name": name, "result": documentToTestJson(doc)]
    }
}

// MARK: - Arrow Trim (arc-length trim of an arrowheaded stroke path)

func cmdToJSON(_ cmd: PathCommand) -> [String: Any] {
    switch cmd {
    case .moveTo(let x, let y): return ["cmd": "M", "x": x, "y": y]
    case .lineTo(let x, let y): return ["cmd": "L", "x": x, "y": y]
    case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
        return ["cmd": "C", "x1": x1, "y1": y1, "x2": x2, "y2": y2, "x": x, "y": y]
    case .quadTo(let x1, let y1, let x, let y):
        return ["cmd": "Q", "x1": x1, "y1": y1, "x": x, "y": y]
    case .closePath: return ["cmd": "Z"]
    default: return ["cmd": "?"]
    }
}

// MARK: - Gradient Remap
//
// LINEAR gradient stop remap onto a split fragment (S-2). Colours travel as
// 8-bit hex in BOTH directions, because a GradientStop's colour IS a hex string
// here while Rust's is a Color with f64 channels -- hex is the widest value the
// two stop models share, so the corpus compares it exactly. The corpus writes
// it without the `#` that a stored colour has here: it is put on going in and
// has to be there coming out, so a stop stored without it is a difference.

func runGradientRemap(_ vectors: [[String: Any]]) -> [[String: Any]] {
    func bbox(_ v: Any?) -> GradientBBox {
        let a = (v as? [Any])?.compactMap { ($0 as? NSNumber)?.doubleValue } ?? []
        func g(_ i: Int) -> Double { i < a.count ? a[i] : 0.0 }
        return (g(0), g(1), g(2), g(3))
    }
    return vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let stops: [GradientStop] = (tc["stops"] as? [[String: Any]] ?? []).map { s in
            GradientStop(
                color: "#" + (s["hex"] as? String ?? "000000"),
                opacity: (s["opacity"] as? NSNumber)?.doubleValue ?? 100.0,
                location: (s["location"] as? NSNumber)?.doubleValue ?? 0.0,
                midpointToNext: (s["midpoint"] as? NSNumber)?.doubleValue ?? 50.0)
        }
        let out = remapLinearStops(
            stops,
            angleDeg: (tc["angle"] as? NSNumber)?.doubleValue ?? 0.0,
            parent: bbox(tc["parent"]),
            fragment: bbox(tc["fragment"]))
        let result: [[String: Any]] = out.map { s in
            ["hex": s.color.hasPrefix("#") ? String(s.color.dropFirst()) : "stored without #: \(s.color)", "opacity": s.opacity,
             "location": s.location, "midpoint": s.midpointToNext]
        }
        return ["name": name, "result": result]
    }
}

func runArrowTrim(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let elem = parseElement(tc["element"]!)
        var d: [PathCommand] = []
        if case .path(let p) = elem { d = p.d }
        let startSb = (tc["start_setback"] as? NSNumber)?.doubleValue ?? 0.0
        let endSb = (tc["end_setback"] as? NSNumber)?.doubleValue ?? 0.0
        // Orientation vectors pin the trim-chord head angles (ARROWFIX2 item 1);
        // a head reports its angle only when armed (its setback > 0).
        if (tc["orient"] as? NSNumber)?.boolValue ?? false {
            let eps = 1e-9
            let (startAngle, endAngle) = ArrowTrim.headAngles(
                d, startSetback: startSb, endSetback: endSb)
            let result: [String: Any] = [
                "start": startSb > eps ? (startAngle as Any) : NSNull(),
                "end": endSb > eps ? (endAngle as Any) : NSNull(),
            ]
            return ["name": name, "result": result]
        }
        let trimmed = ArrowTrim.trimPath(d, startSetback: startSb, endSetback: endSb)
        let result = trimmed.map { cmdToJSON($0) }
        return ["name": name, "result": result]
    }
}

// MARK: - Length (unit-aware parse "12 px" -> pt, and format pt -> "16 px")

func runLength(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let result: Any
        if (tc["function"] as? String) == "parse" {
            let input = tc["input"] as? String ?? ""
            let du = tc["default_unit"] as? String ?? ""
            if let v = Length.parse(input, defaultUnit: du) { result = v } else { result = NSNull() }
        } else {
            let pt = (tc["pt"] as? NSNumber)?.doubleValue  // JSON null/absent -> nil
            let unit = tc["unit"] as? String ?? ""
            let precision = (tc["precision"] as? NSNumber)?.intValue ?? 2
            result = Length.format(pt, unit: unit, precision: precision)
        }
        return ["name": name, "result": result]
    }
}

// MARK: - number_input commit rule

func runNumberCommit(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let text = tc["text"] as? String ?? ""
        let minVal = (tc["min"] as? NSNumber)?.doubleValue
        let maxVal = (tc["max"] as? NSNumber)?.doubleValue
        let committed = numberInputCommit(text: text, min: minVal, max: maxVal)
        return ["name": name, "result": committed ?? NSNull()]
    }
}

// MARK: - color_bar (the Color panel's colour bar: a normalized point -> its colour)

func runColorBar(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let u = (tc["u"] as? NSNumber)?.doubleValue ?? .nan
        let v = (tc["v"] as? NSNumber)?.doubleValue ?? .nan
        return ["name": name, "result": colorBarHex(u, v)]
    }
}

// MARK: - path_project (closest-point projection onto a segment / cubic)
//
// The distance is reported DIVIDED BY the vector's `scale`. The family exists
// for coordinates above ~1e154 — the magnitudes at which a naive
// `(dx*dx + dy*dy).squareRoot()` saturates to +inf while `hypot` does not —
// and an absolute tolerance against a raw 1e200 distance is meaningless (one
// ulp there is ~1.6e184), so the comparison happens on the ratio. `scale` is
// 1.0 for the ordinary-magnitude vectors. Mirrors `run_path_project` in
// jas_dioxus/src/bin/algorithm_roundtrip.rs.

func runPathProject(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let fn = tc["function"] as? String ?? ""
        let a = (tc["args"] as? [NSNumber])?.map { $0.doubleValue } ?? []
        let scale = (tc["scale"] as? NSNumber)?.doubleValue ?? 1.0
        let out: (Double, Double)
        switch fn {
        case "closest_on_line":
            out = closestOnLine(a[0], a[1], a[2], a[3], a[4], a[5])
        case "closest_on_cubic":
            out = closestOnCubic(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9])
        default:
            fputs("Unknown path_project function: \(fn)\n", stderr)
            exit(1)
        }
        return ["name": name,
                "result": ["distance_over_scale": jsonNumber(out.0 / scale),
                           "t": jsonNumber(out.1)]]
    }
}

/// JSON has no infinity or NaN. serde_json emits `null` for a non-finite
/// f64, while `JSONSerialization` throws — which would abort this whole
/// binary and report the family as one opaque ERROR instead of naming the
/// vector that overflowed. Emitting `null` here keeps the two ports'
/// serialization agreeing, so a saturating distance shows up as a localized
/// `distance_over_scale: null` mismatch in both.
private func jsonNumber(_ v: Double) -> Any {
    v.isFinite ? v : NSNull()
}

// MARK: - Color conversion (the Color panel's four primitives)

func runColorConvert(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let ints: ([String: Any], String) -> [Int] = { tc, key in
            (tc[key] as? [NSNumber])?.map { $0.intValue } ?? []
        }
        let floats: ([String: Any], String) -> [Double] = { tc, key in
            (tc[key] as? [NSNumber])?.map { $0.doubleValue } ?? []
        }
        let result: Any
        switch tc["function"] as? String ?? "" {
        case "rgb_to_hsb":
            let a = ints(tc, "rgb")
            let (h, s, b) = rgbToHsb(UInt8(a[0]), UInt8(a[1]), UInt8(a[2]))
            result = [h, s, b]
        case "hsb_to_rgb":
            let a = floats(tc, "hsb")
            let (r, g, b) = hsbToRgb(a[0], a[1], a[2])
            result = [Int(r), Int(g), Int(b)]
        case "rgb_to_cmyk":
            let a = ints(tc, "rgb")
            let (c, m, y, k) = rgbToCmyk(UInt8(a[0]), UInt8(a[1]), UInt8(a[2]))
            result = [c, m, y, k]
        case "panel_channels":
            let a = floats(tc, "float_rgb")
            let ch = panelChannels(rf: a[0], gf: a[1], bf: a[2])
            result = [
                "r": ch.r, "g": ch.g, "bl": ch.bl,
                "h": ch.h, "s": ch.s, "b": ch.b,
                "c": ch.c, "m": ch.m, "y": ch.y, "k": ch.k,
                "hex": ch.hex,
            ] as [String: Any]
        default:
            fputs("Unknown color_convert function: \(tc["function"] ?? "")\n", stderr)
            exit(1)
        }
        return ["name": name, "result": result]
    }
}

// MARK: - Measure

func parseUnit(_ s: String) -> JasLib.Unit {
    switch s {
    case "px": return .px; case "pt": return .pt; case "pc": return .pc
    case "in": return .in; case "cm": return .cm; case "mm": return .mm
    case "em": return .em; case "rem": return .rem
    default: fputs("Unknown unit: \(s)\n", stderr); exit(1)
    }
}

func runMeasure(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let unitStr = tc["unit"] as! String
        let value = tc["value"] as! Double
        let fontSize = tc["font_size"] as? Double ?? 16.0
        let m = Measure(value, parseUnit(unitStr))
        return ["name": name, "result": m.toPx(fontSize: fontSize)]
    }
}

// MARK: - Hit Test

func runHitTest(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let fn = tc["function"] as! String
        let a = tc["args"] as! [Double]
        let result: Bool
        switch fn {
        case "point_in_rect":
            result = pointInRect(a[0], a[1], a[2], a[3], a[4], a[5])
        case "segments_intersect":
            result = segmentsIntersect(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7])
        case "segment_intersects_rect":
            result = segmentIntersectsRect(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7])
        case "rects_intersect":
            result = rectsIntersect(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7])
        case "circle_intersects_rect":
            let filled = tc["filled"] as? Bool ?? true
            result = circleIntersectsRect(a[0], a[1], a[2], a[3], a[4], a[5], a[6], filled: filled)
        case "ellipse_intersects_rect":
            let filled = tc["filled"] as? Bool ?? true
            result = ellipseIntersectsRect(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], filled: filled)
        case "point_in_polygon":
            let poly = parsePolygon(tc["polygon"]!)
            result = pointInPolygon(a[0], a[1], poly)
        // Element-level marquee / lasso. `element` is a test-JSON element
        // (parseElement handles every type, including live compound
        // shapes); `args` is the marquee rect x, y, w, h; `polygon` is the
        // lasso outline.
        case "element_intersects_rect":
            let elem = parseElement(tc["element"]!)
            result = elementIntersectsRect(elem, a[0], a[1], a[2], a[3])
        case "element_intersects_polygon":
            let elem = parseElement(tc["element"]!)
            let poly = parsePolygon(tc["polygon"]!)
            result = elementIntersectsPolygon(elem, poly)
        default:
            fputs("Unknown hit_test function: \(fn)\n", stderr)
            exit(1)
        }
        return ["name": name, "result": result] as [String: Any]
    }
}

// MARK: - Boolean

/// Read a corpus vector's declared fill rule. Absent means EVEN-ODD —
/// the algorithm layer's default for a bare ring list. Mirrors
/// `parse_fill_rule` in the Rust runner. See transcripts/BOOLEAN.md
/// "Fill rule: the polygon set carries it".
func parseFillRule(_ v: Any?) -> BoolFillRule {
    switch v as? String {
    case "nonzero": return .nonzero
    case "evenodd", nil: return .evenodd
    case let other?:
        fputs("Unknown fill_rule: \(other)\n", stderr)
        exit(1)
    }
}

func runBoolean(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let fn = tc["function"] as! String
        // Each operand DECLARES its fill rule (the carried-rule law,
        // transcripts/BOOLEAN.md). Absent, it is even-odd: the standing
        // convention for a bare ring list, and what booleanUnion and
        // friends read.
        let a = BoolRuledPolygonSet(parsePolygonSet(tc["a"]!),
                                    rule: parseFillRule(tc["a_fill_rule"]))
        let b = BoolRuledPolygonSet(parsePolygonSet(tc["b"]!),
                                    rule: parseFillRule(tc["b_fill_rule"]))
        let res: BoolPolygonSet
        switch fn {
        case "union":     res = booleanUnionRuled(a, b)
        case "intersect": res = booleanIntersectRuled(a, b)
        case "subtract":  res = booleanSubtractRuled(a, b)
        case "exclude":   res = booleanExcludeRuled(a, b)
        default:
            fputs("Unknown boolean function: \(fn)\n", stderr)
            exit(1)
        }
        let expected = tc["expected"] as! [String: Any]
        let samplePts = (expected["sample_points"] as? [[String: Any]]) ?? []
        let samples: [[String: Any]] = samplePts.map { sp in
            let pt = parsePoint(sp["point"]!)
            let inside = pointInPolygonSet(res, pt)
            return ["point": [pt.0, pt.1], "inside": inside] as [String: Any]
        }
        let rings: [[[Double]]] = res.map { ring in ring.map { [$0.0, $0.1] } }
        return ["name": name, "result": [
            "area": polygonSetArea(res),
            "ring_count": res.count,
            "sample_points": samples,
            "rings": rings
        ] as [String: Any]] as [String: Any]
    }
}

// MARK: - Boolean Normalize

func runBooleanNormalize(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let input = parsePolygonSet(tc["input"]!)
        let res = normalize(input, parseFillRule(tc["fill_rule"]))
        let rings: [[[Double]]] = res.map { ring in ring.map { [$0.0, $0.1] } }
        return ["name": name, "result": [
            "area": polygonSetArea(res),
            "ring_count": res.count,
            "all_rings_simple": allRingsSimple(res),
            "rings": rings
        ] as [String: Any]] as [String: Any]
    }
}

// MARK: - Polygon Metrics
//
// Gates the harness's OWN instruments. No boolean operation runs here:
// the fixture's ring sets go straight into
// Sources/Algorithms/PolygonMetrics.swift, so a red vector accuses a
// measuring instrument and nothing else. Fixture shape:
//   { name, rings: [[[x,y]...]...], sample_points: [[x,y]...] }

func runPolygonMetrics(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let rings = parsePolygonSet(tc["rings"]!)
        let raw = (tc["sample_points"] as? [Any]) ?? []
        let samples: [[String: Any]] = raw.map { p in
            let pt = parsePoint(p)
            return ["point": [pt.0, pt.1], "inside": pointInPolygonSet(rings, pt)]
        }
        return ["name": name, "result": [
            "ring_count": rings.count,
            "ring_signed_areas": rings.map { ringSignedArea($0) },
            "ring_simple": rings.map { isRingSimple($0) },
            "all_rings_simple": allRingsSimple(rings),
            "area": polygonSetArea(rings),
            "sample_points": samples
        ] as [String: Any]] as [String: Any]
    }
}

// MARK: - Fit Curve

func runFitCurve(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let points = parsePoints(tc["points"]!)
        let error = tc["error"] as! Double
        let segs = fitCurve(points: points, error: error)
        let segJson: [[Double]] = segs.map {
            [$0.p1x, $0.p1y, $0.c1x, $0.c1y, $0.c2x, $0.c2y, $0.p2x, $0.p2y]
        }
        return ["name": name, "result": [
            "segment_count": segs.count,
            "segments": segJson
        ] as [String: Any]] as [String: Any]
    }
}

// MARK: - Shape Recognize

func runShapeRecognize(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let points = parsePoints(tc["points"]!)
        var cfg = RecognizeConfig()
        if let cfgDict = tc["config"] as? [String: Any],
           let tol = cfgDict["tolerance"] as? Double {
            cfg.tolerance = tol
        }
        let shape = recognize(points, cfg)
        let resultVal: Any = shape.map { shapeToDict($0) } ?? NSNull()
        return ["name": name, "result": resultVal] as [String: Any]
    }
}

func shapeToDict(_ shape: RecognizedShape) -> [String: Any] {
    switch shape {
    case .line(let a, let b):
        return ["kind": "line", "params": ["ax": a.0, "ay": a.1, "bx": b.0, "by": b.1]]
    case .triangle(let pts):
        return ["kind": "triangle", "params": [
            "pts": [[pts.0.0, pts.0.1], [pts.1.0, pts.1.1], [pts.2.0, pts.2.1]]
        ]]
    case .rectangle(let x, let y, let w, let h):
        let kind = abs(w - h) < 1e-9 ? "square" : "rectangle"
        return ["kind": kind, "params": ["x": x, "y": y, "w": w, "h": h]]
    case .roundRect(let x, let y, let w, let h, let r):
        return ["kind": "round_rect", "params": ["x": x, "y": y, "w": w, "h": h, "r": r]]
    case .circle(let cx, let cy, let r):
        return ["kind": "circle", "params": ["cx": cx, "cy": cy, "r": r]]
    case .ellipse(let cx, let cy, let rx, let ry):
        return ["kind": "ellipse", "params": ["cx": cx, "cy": cy, "rx": rx, "ry": ry]]
    case .arrow(let tail, let tip, let hl, let hw, let sw):
        return ["kind": "arrow", "params": [
            "tail_x": tail.0, "tail_y": tail.1,
            "tip_x": tip.0, "tip_y": tip.1,
            "head_len": hl, "head_half_width": hw, "shaft_half_width": sw
        ]]
    case .lemniscate(let center, let a, let horizontal):
        return ["kind": "lemniscate", "params": [
            "cx": center.0, "cy": center.1, "a": a, "horizontal": horizontal
        ]]
    case .scribble(let points):
        let pts: [[Double]] = points.map { [$0.0, $0.1] }
        return ["kind": "scribble", "params": ["points": pts]]
    }
}

// MARK: - Planar

func runPlanar(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let polylines = (tc["polylines"] as! [Any]).map { parsePoints($0) }
        let graph = PlanarGraph.build(polylines)
        let fc = graph.faceCount
        var areas: [Double] = (0..<fc).map { graph.faceNetArea(FaceId($0)) }
        areas.sort()
        let expected = tc["expected"] as! [String: Any]
        let samplePts = (expected["sample_points"] as? [[String: Any]]) ?? []
        let samples: [[String: Any]] = samplePts.map { sp in
            let pt = parsePoint(sp["point"]!)
            let hit = graph.hitTest(pt)
            return ["point": [pt.0, pt.1], "inside_any_face": hit != nil] as [String: Any]
        }
        return ["name": name, "result": [
            "face_count": fc,
            "face_areas_sorted": areas,
            "sample_points": samples
        ] as [String: Any]] as [String: Any]
    }
}

// MARK: - Text Layout

func runTextLayout(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let content = tc["content"] as! String
        let maxWidth = tc["max_width"] as! Double
        let fontSize = tc["font_size"] as! Double
        let charWidth = tc["char_width"] as! Double
        let measure = fixedCharWidthMeasure(charWidth, tc["pairs"] as? [String: Double] ?? [:])
        let layout = layoutText(content, maxWidth: maxWidth, fontSize: fontSize,
                                measure: measure)
        let glyphs: [[String: Any]] = layout.glyphs.map { g in
            ["idx": g.idx, "line": g.line, "x": g.x, "right": g.right] as [String: Any]
        }
        return ["name": name, "result": [
            "line_count": layout.lines.count,
            "char_count": layout.charCount,
            "glyphs": glyphs
        ] as [String: Any]] as [String: Any]
    }
}

// MARK: - Text Layout Paragraph (Phase 11 parity)

private func parseAlign(_ value: Any?) -> TextAlign {
    switch value as? String {
    case "center": return .center
    case "right": return .right
    case "justify": return .justify
    default: return .left
    }
}

private func parseSeg(_ d: [String: Any]) -> ParagraphSegment {
    let dflt = ParagraphSegment()
    func dbl(_ k: String, _ def: Double) -> Double {
        (d[k] as? Double) ?? def
    }
    func bl(_ k: String) -> Bool { (d[k] as? Bool) ?? false }
    func it(_ k: String, _ def: Int) -> Int { (d[k] as? Int) ?? def }
    return ParagraphSegment(
        charStart: it("char_start", 0),
        charEnd: it("char_end", 0),
        leftIndent: dbl("left_indent", dflt.leftIndent),
        rightIndent: dbl("right_indent", dflt.rightIndent),
        firstLineIndent: dbl("first_line_indent", dflt.firstLineIndent),
        spaceBefore: dbl("space_before", dflt.spaceBefore),
        spaceAfter: dbl("space_after", dflt.spaceAfter),
        textAlign: parseAlign(d["text_align"]),
        listStyle: d["list_style"] as? String,
        markerGap: dbl("marker_gap", dflt.markerGap),
        hangingPunctuation: bl("hanging_punctuation"),
        wordSpacingMin: dbl("word_spacing_min", dflt.wordSpacingMin),
        wordSpacingDesired: dbl("word_spacing_desired", dflt.wordSpacingDesired),
        wordSpacingMax: dbl("word_spacing_max", dflt.wordSpacingMax),
        lastLineAlign: parseAlign(d["last_line_align"]),
        hyphenate: bl("hyphenate"),
        hyphenateMinWord: it("hyphenate_min_word", dflt.hyphenateMinWord),
        hyphenateMinBefore: it("hyphenate_min_before", dflt.hyphenateMinBefore),
        hyphenateMinAfter: it("hyphenate_min_after", dflt.hyphenateMinAfter),
        hyphenateBias: it("hyphenate_bias", dflt.hyphenateBias))
}

func runTextLayoutParagraph(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let content = tc["content"] as! String
        let maxWidth = tc["max_width"] as! Double
        let fontSize = tc["font_size"] as! Double
        let charWidth = tc["char_width"] as! Double
        let segs: [ParagraphSegment] = (tc["paragraphs"] as? [[String: Any]] ?? [])
            .map(parseSeg)
        let measure = fixedCharWidthMeasure(charWidth, tc["pairs"] as? [String: Double] ?? [:])
        let layout = layoutTextWithParagraphs(content, maxWidth: maxWidth,
                                                fontSize: fontSize,
                                                paragraphs: segs,
                                                measure: measure)
        let glyphs: [[String: Any]] = layout.glyphs.map { g in
            ["idx": g.idx, "line": g.line, "x": g.x, "right": g.right]
                as [String: Any]
        }
        return ["name": name, "result": [
            "line_count": layout.lines.count,
            "char_count": layout.charCount,
            "glyphs": glyphs
        ] as [String: Any]] as [String: Any]
    }
}

// MARK: - Path Text Layout

func runPathTextLayout(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as! String
        let pathCmds = parsePathCommands(tc["path"]!)
        let content = tc["content"] as! String
        let startOffset = tc["start_offset"] as! Double
        let fontSize = tc["font_size"] as! Double
        let charWidth = tc["char_width"] as! Double
        let measure = fixedCharWidthMeasure(charWidth, tc["pairs"] as? [String: Double] ?? [:])
        let layout = layoutPathText(pathCmds, content: content,
                                    startOffset: startOffset, fontSize: fontSize,
                                    spacing: tc["letter_spacing"] as? Double ?? 0, measure: measure)
        let glyphs: [[String: Any]] = layout.glyphs.map { g in
            ["idx": g.idx, "cx": g.cx, "cy": g.cy, "angle": g.angle,
             "overflow": g.overflow] as [String: Any]
        }
        // Row 112: the caret at index 0, which an EMPTY session draws at
        // start_offset along the tangent; null only on a degenerate path.
        let caret: Any = layout.cursorPos(0).map { (x, y, angle) in
            ["x": x, "y": y, "angle": angle] as [String: Any]
        } ?? NSNull()
        return ["name": name, "result": [
            "total_length": layout.totalLength,
            "char_count": layout.charCount,
            "glyphs": glyphs,
            "caret": caret
        ] as [String: Any]] as [String: Any]
    }
}

// MARK: - JSON Parsing Helpers

func parsePoint(_ v: Any) -> (Double, Double) {
    let arr = v as! [Double]
    return (arr[0], arr[1])
}

func parsePoints(_ v: Any) -> [(Double, Double)] {
    (v as! [[Double]]).map { ($0[0], $0[1]) }
}

func parsePolygon(_ v: Any) -> [(Double, Double)] {
    parsePoints(v)
}

func parsePolygonSet(_ v: Any) -> BoolPolygonSet {
    (v as! [Any]).map { parsePoints($0) }
}

func parsePathCommands(_ v: Any) -> [PathCommand] {
    (v as! [[String: Any]]).map { c in
        let cmd = c["cmd"] as! String
        switch cmd {
        case "M": return .moveTo(c["x"] as! Double, c["y"] as! Double)
        case "L": return .lineTo(c["x"] as! Double, c["y"] as! Double)
        case "C": return .curveTo(x1: c["x1"] as! Double, y1: c["y1"] as! Double,
                                   x2: c["x2"] as! Double, y2: c["y2"] as! Double,
                                   x: c["x"] as! Double, y: c["y"] as! Double)
        case "Q": return .quadTo(x1: c["x1"] as! Double, y1: c["y1"] as! Double,
                                  x: c["x"] as! Double, y: c["y"] as! Double)
        case "Z": return .closePath
        default:
            fputs("Unknown path command: \(cmd)\n", stderr)
            exit(1)
        }
    }
}

// MARK: - Geometry Helpers
//
// The region metrics every boolean golden is expressed in live in
// Sources/Algorithms/PolygonMetrics.swift -- one copy, gated by the
// `polygon_metrics` corpus family. They used to be hand-pasted here.

func crossProduct(_ ux: Double, _ uy: Double, _ vx: Double, _ vy: Double) -> Double {
    ux * vy - uy * vx
}

// MARK: - align

func runAlign(_ vectors: [[String: Any]]) -> [[String: Any]] {
    var out: [[String: Any]] = []
    for v in vectors {
        let op = v["op"] as? String ?? ""
        let rectsRaw = v["rects"] as? [[Double]] ?? []
        let rects: [Element] = rectsRaw.map {
            .rect(Rect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]))
        }
        let pairs: [(ElementPath, Element)] = rects.enumerated().map { (i, e) in
            ([i], e)
        }
        let usePreview = v["use_preview_bounds"] as? Bool ?? false
        let boundsFn: AlignBoundsFn = usePreview ? alignPreviewBounds : alignGeometricBounds

        let refRaw = v["reference"] as? [String: Any] ?? [:]
        let refKind = refRaw["kind"] as? String ?? "selection"
        let reference: AlignReference
        switch refKind {
        case "selection":
            reference = .selection(alignUnionBounds(rects, boundsFn))
        case "artboard":
            let bb = refRaw["bbox"] as? [Double] ?? [0, 0, 0, 0]
            reference = .artboard((bb[0], bb[1], bb[2], bb[3]))
        case "key_object":
            let idx = (refRaw["index"] as? NSNumber)?.intValue ?? 0
            reference = .keyObject(bbox: boundsFn(rects[idx]), path: [idx])
        default:
            reference = .selection((0, 0, 0, 0))
        }

        let explicitGap: Double? = (v["explicit_gap"] as? NSNumber)?.doubleValue

        let translations: [AlignTranslation]
        switch op {
        case "align_left": translations = alignLeft(pairs, reference, boundsFn)
        case "align_horizontal_center": translations = alignHorizontalCenter(pairs, reference, boundsFn)
        case "align_right": translations = alignRight(pairs, reference, boundsFn)
        case "align_top": translations = alignTop(pairs, reference, boundsFn)
        case "align_vertical_center": translations = alignVerticalCenter(pairs, reference, boundsFn)
        case "align_bottom": translations = alignBottom(pairs, reference, boundsFn)
        case "distribute_left": translations = distributeLeft(pairs, reference, boundsFn)
        case "distribute_horizontal_center": translations = distributeHorizontalCenter(pairs, reference, boundsFn)
        case "distribute_right": translations = distributeRight(pairs, reference, boundsFn)
        case "distribute_top": translations = distributeTop(pairs, reference, boundsFn)
        case "distribute_vertical_center": translations = distributeVerticalCenter(pairs, reference, boundsFn)
        case "distribute_bottom": translations = distributeBottom(pairs, reference, boundsFn)
        case "distribute_vertical_spacing":
            translations = distributeVerticalSpacing(pairs, reference, explicitGap, boundsFn)
        case "distribute_horizontal_spacing":
            translations = distributeHorizontalSpacing(pairs, reference, explicitGap, boundsFn)
        default: translations = []
        }

        let ts: [[String: Any]] = translations.map {
            ["path": $0.path, "dx": $0.dx, "dy": $0.dy]
        }
        out.append(["translations": ts])
    }
    return out
}

// MARK: - Arrangement (the shared segment-splitting primitive)
//
// `arrangementSplitPoints` and `arrangementAddOrFindVertex` are the first
// stage of BOTH the planar-graph extractor and the boolean ring normalizer,
// and until this verb existed neither had any cross-language witness: their
// whole assurance was 11 Rust tests and 11 Swift tests mirrored by hand.
//
// The `endpoint` field is load-bearing and is NOT a tolerance quantity. The
// module contracts that a returned point is TAKEN FROM an existing endpoint
// whenever a parameter sits at one, bit-exactly, because that is what lets
// the caller's dedup fuse a T-junction into a single vertex. A tolerance
// comparison cannot tell (5.0, 0.0) from (4.999999999999999, 0.0), so each
// point reports which input endpoint it is BIT-IDENTICAL to -- first match
// in the order a1, a2, b1, b2 -- and that string is compared exactly.

private func arrangementEndpointName(
    _ p: (Double, Double),
    _ a1: (Double, Double), _ a2: (Double, Double),
    _ b1: (Double, Double), _ b2: (Double, Double)
) -> Any {
    for (name, q) in [("a1", a1), ("a2", a2), ("b1", b1), ("b2", b2)] {
        if p.0 == q.0 && p.1 == q.1 { return name }
    }
    return NSNull()
}

private func arrangementPoint(_ v: Any?) -> (Double, Double) {
    guard let a = v as? [Any], a.count >= 2,
          let x = (a[0] as? NSNumber)?.doubleValue,
          let y = (a[1] as? NSNumber)?.doubleValue else {
        fputs("arrangement: point must be [x, y]\n", stderr)
        exit(1)
    }
    return (x, y)
}

func runArrangement(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let function = tc["function"] as? String ?? ""
        var result: [String: Any]
        switch function {
        case "split_points":
            guard let a = tc["a"] as? [Any], let b = tc["b"] as? [Any] else {
                fputs("arrangement: `a` / `b` missing\n", stderr)
                exit(1)
            }
            let a1 = arrangementPoint(a[0]), a2 = arrangementPoint(a[1])
            let b1 = arrangementPoint(b[0]), b2 = arrangementPoint(b[1])
            let pts: [[String: Any]] = arrangementSplitPoints(a1, a2, b1, b2).map {
                (p, s, t) in
                ["p": [p.0, p.1], "s": s, "t": t,
                 "endpoint": arrangementEndpointName(p, a1, a2, b1, b2)]
            }
            result = ["points": pts]
        case "add_or_find_vertex":
            guard let seed = tc["vertices"] as? [Any],
                  let queries = tc["points"] as? [Any] else {
                fputs("arrangement: `vertices` / `points` missing\n", stderr)
                exit(1)
            }
            var verts: [(Double, Double)] = seed.map { arrangementPoint($0) }
            let indices: [Int] = queries.map {
                arrangementAddOrFindVertex(&verts, arrangementPoint($0))
            }
            result = ["indices": indices, "vertices": verts.map { [$0.0, $0.1] }]
        default:
            fputs("Unknown arrangement function: \(function)\n", stderr)
            exit(1)
        }
        return ["name": name, "result": result]
    }
}

// MARK: - Transform Apply (the Scale / Rotate / Shear matrix builders)
//
// Every transform dialog and every transform tool routes through these four
// functions, and none of them had a cross-language witness. The matrix is
// reported as its six components in FULL precision -- the MATRIXPRECISION
// ruling is that multipliers keep full precision and only positions round to
// four -- plus the transformed image of two probe points, so a matrix that is
// right in its components and wrong in its pivot cannot pass.

private func transformJSON(_ t: Transform) -> [String: Any] {
    // Two probe points, applied through the matrix: the pivot arithmetic
    // (translate(-r) * base * translate(r)) lives entirely in `e` and `f`,
    // and a reader comparing only a...d would not see it move.
    func apply(_ x: Double, _ y: Double) -> [Double] {
        [t.a * x + t.c * y + t.e, t.b * x + t.d * y + t.f]
    }
    return ["m": [t.a, t.b, t.c, t.d, t.e, t.f],
            "origin_image": apply(0, 0),
            "probe_image": apply(100, 40)]
}

func runTransformApply(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let function = tc["function"] as? String ?? ""
        func n(_ k: String, _ d: Double) -> Double {
            (tc[k] as? NSNumber)?.doubleValue ?? d
        }
        var result: [String: Any]
        switch function {
        case "scale_matrix":
            result = transformJSON(TransformApply.scaleMatrix(
                sx: n("sx", 1), sy: n("sy", 1), rx: n("rx", 0), ry: n("ry", 0)))
        case "rotate_matrix":
            result = transformJSON(TransformApply.rotateMatrix(
                thetaDeg: n("theta_deg", 0), rx: n("rx", 0), ry: n("ry", 0)))
        case "shear_matrix":
            result = transformJSON(TransformApply.shearMatrix(
                angleDeg: n("angle_deg", 0),
                axis: tc["axis"] as? String ?? "horizontal",
                axisAngleDeg: n("axis_angle_deg", 0),
                rx: n("rx", 0), ry: n("ry", 0)))
        case "stroke_width_factor":
            result = ["factor": TransformApply.strokeWidthFactor(
                sx: n("sx", 1), sy: n("sy", 1))]
        default:
            fputs("Unknown transform_apply function: \(function)\n", stderr)
            exit(1)
        }
        return ["name": name, "result": result]
    }
}

// MARK: - Paragraph Markers (the list-marker half of TextLayoutParagraph)
//
// The `text_layout_paragraph` verb drives `layoutWithParagraphs`; it does NOT
// reach the file of the same name. Those five functions are called only from
// the RENDERER (CanvasSubwindow.swift, canvas/render.rs), so every ordered
// list an artist draws goes through arithmetic no corpus family watched.

func runParagraphMarkers(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let function = tc["function"] as? String ?? ""
        var result: [String: Any]
        switch function {
        case "marker_text":
            result = ["text": markerText(tc["list_style"] as? String ?? "",
                                         counter: (tc["counter"] as? NSNumber)?.intValue ?? 0)]
        case "to_alpha":
            result = ["text": toAlpha((tc["n"] as? NSNumber)?.intValue ?? 0,
                                      upper: (tc["upper"] as? NSNumber)?.boolValue ?? false)]
        case "to_roman":
            result = ["text": toRoman((tc["n"] as? NSNumber)?.intValue ?? 0,
                                      upper: (tc["upper"] as? NSNumber)?.boolValue ?? false)]
        case "compute_counters":
            // Only `listStyle` is consulted, so the fixture carries a bare
            // style list rather than whole segments.
            let styles = (tc["styles"] as? [Any]) ?? []
            let segs: [ParagraphSegment] = styles.map { s in
                var seg = ParagraphSegment(charStart: 0, charEnd: 0)
                seg.listStyle = s as? String
                return seg
            }
            result = ["counters": computeCounters(segs)]
        default:
            fputs("Unknown paragraph_markers function: \(function)\n", stderr)
            exit(1)
        }
        return ["name": name, "result": result]
    }
}

// MARK: - Hyphenator (Liang-style pattern hyphenation)
//
// Both public functions. `splitPattern` is the parser the whole table is read
// through, so a divergence there mis-hyphenates every word silently rather
// than loudly.

func runHyphenator(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let function = tc["function"] as? String ?? ""
        var result: [String: Any]
        switch function {
        case "split_pattern":
            let (letters, digits) = splitPattern(tc["pattern"] as? String ?? "")
            result = ["letters": letters, "digits": digits.map { Int($0) }]
        case "hyphenate":
            let word = tc["word"] as? String ?? ""
            let pats = (tc["patterns"] as? [String]) ?? []
            let breaks = hyphenate(word, patterns: pats,
                                   minBefore: (tc["min_before"] as? NSNumber)?.intValue ?? 0,
                                   minAfter: (tc["min_after"] as? NSNumber)?.intValue ?? 0)
            // The break MASK is the primitive answer; the hyphenated spelling
            // is the same answer a human can read, and a reader who can only
            // check one should check that one.
            var spelled = ""
            for (i, c) in Array(word).enumerated() {
                if i > 0 && i < breaks.count && breaks[i] { spelled.append("-") }
                spelled.append(c)
            }
            result = ["breaks": breaks, "spelled": spelled]
        default:
            fputs("Unknown hyphenator function: \(function)\n", stderr)
            exit(1)
        }
        return ["name": name, "result": result]
    }
}

// MARK: - Simplify (polyline -> Bezier: the Object > Simplify command and the
//         tail of every boolean result)

func runSimplify(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let pts = ((tc["points"] as? [Any]) ?? []).map { arrangementPoint($0) }
        let precision = (tc["precision"] as? NSNumber)?.doubleValue ?? 1.0
        let closed = (tc["closed"] as? NSNumber)?.boolValue ?? false
        let out: [PathCommand]
        if let angle = (tc["corner_angle"] as? NSNumber)?.doubleValue {
            out = simplifyPolyline(pts, precision: precision, closed: closed,
                                   cornerAngleThreshold: angle)
        } else {
            out = simplifyPolyline(pts, precision: precision, closed: closed)
        }
        return ["name": name, "result": out.map { cmdToJSON($0) }]
    }
}

// MARK: - Dash Renderer (every dashed stroke the app draws)
//
// The output is a LIST OF SUB-PATHS, one per dash, in arc-length order, so the
// family pins the dash BOUNDARIES and not merely the total ink.

func runDashRenderer(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let elem = parseElement(tc["element"]!)
        var d: [PathCommand] = []
        if case .path(let p) = elem { d = p.d }
        let dash = ((tc["dash_array"] as? [Any]) ?? []).map {
            ($0 as? NSNumber)?.doubleValue ?? 0
        }
        let align = (tc["align_anchors"] as? NSNumber)?.boolValue ?? false
        let subpaths = DashRenderer.expandDashedStroke(
            path: d, dashArray: dash, alignAnchors: align)
        return ["name": name,
                "result": ["subpaths": subpaths.map { $0.map { cmdToJSON($0) } }]]
    }
}

// MARK: - The three PATH BRUSHES: art warp, pattern tiling, bristles
//
// One shape, three families. Each takes a stroke path plus a brush and
// returns a list of polygons (or, for the bristle brush, polylines) in
// document coordinates. `art_flatten` already gates the FIRST-SUBPATH WALKER
// all three sit on; nothing gated the warp, the tiling or the bristle spread
// above it, so an S-4 fix at the walker could be undone by a divergence one
// level up and no family would say so.

private func brushPolys(_ v: Any?) -> [[[Double]]] {
    ((v as? [Any]) ?? []).map { poly in
        ((poly as? [Any]) ?? []).map { pt in
            let p = arrangementPoint(pt)
            return [p.0, p.1]
        }
    }
}

private func brushPath(_ tc: [String: Any]) -> [PathCommand] {
    let elem = parseElement(tc["element"]!)
    if case .path(let p) = elem { return p.d }
    return []
}

func runArtAlongPath(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let b = (tc["brush"] as? [String: Any]) ?? [:]
        func n(_ k: String, _ d: Double) -> Double { (b[k] as? NSNumber)?.doubleValue ?? d }
        func f(_ k: String) -> Bool { (b[k] as? NSNumber)?.boolValue ?? false }
        let brush = ArtBrush(artworkWidth: n("artwork_width", 0),
                             artworkHeight: n("artwork_height", 0),
                             artwork: brushPolys(b["artwork"]),
                             scale: n("scale", 100),
                             flipAcross: f("flip_across"), flipAlong: f("flip_along"),
                             strokeWeight: n("stroke_weight", 1))
        return ["name": name, "result": artAlongPath(brushPath(tc), brush)]
    }
}

func runPatternAlongPath(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let b = (tc["brush"] as? [String: Any]) ?? [:]
        func n(_ k: String, _ d: Double) -> Double { (b[k] as? NSNumber)?.doubleValue ?? d }
        func f(_ k: String) -> Bool { (b[k] as? NSNumber)?.boolValue ?? false }
        let brush = PatternBrush(tileWidth: n("tile_width", 0),
                                 tileHeight: n("tile_height", 0),
                                 side: brushPolys(b["side"]),
                                 scale: n("scale", 100), spacing: n("spacing", 0),
                                 flipAcross: f("flip_across"), flipAlong: f("flip_along"),
                                 strokeWeight: n("stroke_weight", 1))
        return ["name": name, "result": patternAlongPath(brushPath(tc), brush)]
    }
}

func runBristleStroke(_ vectors: [[String: Any]]) -> [[String: Any]] {
    vectors.map { tc in
        let name = tc["name"] as? String ?? ""
        let b = (tc["brush"] as? [String: Any]) ?? [:]
        func n(_ k: String, _ d: Double) -> Double { (b[k] as? NSNumber)?.doubleValue ?? d }
        let brush = BristleBrush(size: n("size", 1), density: n("density", 50),
                                 thickness: n("thickness", 50), opacity: n("opacity", 100),
                                 strokeWeight: n("stroke_weight", 1))
        // The three DERIVED scalars are reported alongside the polylines
        // because the caller strokes with them: a port that agreed on every
        // bristle centreline and disagreed on the alpha would paint a visibly
        // different stroke and compare green.
        return ["name": name, "result": [
            "count": brush.count(),
            "line_width": brush.lineWidth(),
            "alpha": brush.alpha(),
            "bristles": bristleStroke(brushPath(tc), brush),
        ]]
    }
}
