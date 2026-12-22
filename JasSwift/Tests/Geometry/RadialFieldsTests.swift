import Testing
import Foundation
import CoreGraphics
@testable import JasLib

/// Where a radial stands and how far a gradient goes (GRADIENT.md).
///
/// `svg_gradients/radial_fields.json`: how the canonical gradient is read and
/// written. Reference twin: `workspace_interpreter/tests/test_radial_fields.py`;
/// Rust twin: `test_json.rs::radial_fields_corpus`.
@Test func radialFieldsCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures")
        .appendingPathComponent("svg_gradients/radial_fields.json"))
    let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count == 14 && corpus["count"] as? Int == 14)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let g = try #require(parseGradient(c["read"]))
        let want = try #require(c["fields"] as? [String: Any])
        let got: [String: Double?] = [
            "angle": g.angle, "aspect_ratio": g.aspectRatio, "radius": g.radius,
            "center_x": g.centerX, "center_y": g.centerY, "focus_x": g.focusX, "focus_y": g.focusY]
        #expect(Set(want.keys) == Set(got.keys).union(["spread_method"]), "\(name): the fields asked about")
        for (key, value) in got {
            #expect(value == (want[key] as? NSNumber)?.doubleValue, "\(name): \(key)")
        }
        #expect(g.spreadMethod.rawValue == want["spread_method"] as? String, "\(name): spread_method")

        let written = gradientJson(g)
        #expect(written == c["written"] as? String, "\(name): wrote \(written)")
        // What is written is read as the same gradient, and not as an old one.
        let again = try JSONSerialization.jsonObject(with: Data(written.utf8))
        #expect(parseGradient(again) == g, "\(name): is another gradient when it is read again")
    }
}

/// Every place in `v` that holds a number or a boolean, one for each (kind of
/// the object it is in, key). A step is a key or an index.
private func kindsOfLeaf(_ v: Any, _ holder: String, _ at: [Any], _ seen: inout Set<String>, _ out: inout [[Any]]) {
    if let m = v as? [String: Any] {
        let holder = m["type"] as? String ?? holder
        for k in m.keys.sorted() where k != "selection" {  // index paths: strict by design
            if m[k] is NSNumber {
                if seen.insert("\(holder).\(k)").inserted { out.append(at + [k]) }
            } else { kindsOfLeaf(m[k]!, "\(holder).\(k)", at + [k], &seen, &out) }
        }
    } else if let a = v as? [Any] {
        for (i, c) in a.enumerated() {
            if c is NSNumber {
                if seen.insert("\(holder)[]").inserted { out.append(at + [i]) }
            } else { kindsOfLeaf(c, holder, at + [i], &seen, &out) }
        }
    }
}

private func replacing(_ v: Any, _ at: ArraySlice<Any>, _ to: (Any) -> Any) -> Any {
    guard let step = at.first else { return to(v) }
    if let k = step as? String, var m = v as? [String: Any] {
        m[k] = replacing(m[k]!, at.dropFirst(), to); return m
    }
    var a = v as! [Any]; let i = step as! Int
    a[i] = replacing(a[i], at.dropFirst(), to); return a
}

/// Item 22's law for a whole document: a value of the wrong kind reads as `null`
/// does. Twin of Rust's `a_value_of_the_wrong_kind_reads_as_null`, which says
/// what is left out and why.
@Test func aValueOfTheWrongKindReadsAsNull() throws {
    let dir = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures/expected")
    let files = try FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)
        .filter { $0.pathExtension == "json" }.sorted { $0.path < $1.path }
    func read(_ v: Any) throws -> String {
        documentToTestJson(testJsonToDocument(String(decoding: try JSONSerialization.data(withJSONObject: v), as: UTF8.self)))
    }
    var seen = Set<String>(), asked = 0, wrong: [String] = []
    for f in files {
        guard let doc = try? JSONSerialization.jsonObject(with: Data(contentsOf: f)) as? [String: Any],
              doc["layers"] != nil else { continue }
        var places: [[Any]] = []
        kindsOfLeaf(doc, "doc", [], &seen, &places)
        for p in places {
            let keys = p.map { $0 as? String ?? "" }
            if keys.last == "radius", keys.dropLast().last?.hasSuffix("_gradient") == true { continue }
            if keys.last == "scale_strokes" || keys.contains("points") || keys.contains("params") { continue }
            let other = replacing(doc, p[...]) { v in (v as! NSNumber).isBool ? NSNumber(value: 1) : NSNumber(value: true) }
            let none = replacing(doc, p[...]) { _ in NSNull() }
            asked += 1
            if try read(other) != read(none) { wrong.append("\(f.lastPathComponent) \(p)") }
        }
    }
    #expect(asked > 200, "the shared documents shrank: \(asked)")
    #expect(wrong.isEmpty, "\(wrong.count) of \(asked):\n\(wrong.joined(separator: "\n"))")
}

@Test func lenientGradientJsonCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures")
        .appendingPathComponent("svg_gradients/lenient_json.json"))
    let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 6)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let g = try #require(parseGradient(c["read"]))
        let got = gradientJson(g)
        let want = try #require(c["written"] as? String)
        #expect(got == want, "\(name):\n  got =\(got)\n  want=\(want)")
    }
}

/// The model's own JSON (`Codable`) says the same, and reads an old radial as
/// what it was.
@Test func aGradientsOwnJsonKeepsItsPlace() throws {
    let whole = everyFieldSet()
    #expect(try JSONDecoder().decode(Gradient.self, from: JSONEncoder().encode(whole)) == whole)
    let old = #"{"type": "radial", "angle": 45, "aspect_ratio": 150}"#
    let g = try JSONDecoder().decode(Gradient.self, from: Data(old.utf8))
    #expect((g.radius, g.aspectRatio, g.angle) == (150, 100, 0))
}

/// A gradient in which no field has its default.
private func everyFieldSet() -> Gradient {
    Gradient(type: .radial, angle: 15, aspectRatio: 60, method: .smooth, dither: true, strokeSubMode: .along,
             stops: [GradientStop(color: "#102030", opacity: 90, location: 0, midpointToNext: 40),
                     GradientStop(color: "#405060", opacity: 80, location: 50, midpointToNext: 60),
                     GradientStop(color: "#708090", opacity: 70, location: 100, midpointToNext: 50)],
             nodes: [], radius: 120, centerX: 0.3, centerY: 0.7, focusX: 0.4, focusY: 0.6, spreadMethod: .repeat)
}

/// A radial is as wide as its radius says and as high as its aspect ratio makes
/// it, and one from a file of before is the circle that it was. Read from the
/// canvas: from the middle to the right, and from the middle down, the colour goes
/// from red to blue as the distance goes from nothing to the half-axis. (What a
/// turn, a moved centre and a focus do is asked by `paint/radials.json`.)
@Test func aRadialReachesAsFarAsItsNumbersSay() throws {
    let size = 100
    /// The part of the way to blue: ten and forty to the right, ten and forty down.
    func reach(_ g: Gradient) throws -> [Double] {
        let ctx = try #require(CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: size * 4,
                                         space: CGColorSpaceCreateDeviceRGB(),
                                         bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        // The rows of a bitmap go down, as the page does.
        ctx.translateBy(x: 0, y: CGFloat(size))
        ctx.scaleBy(x: 1, y: -1)
        var shape = ShapeOutline([.moveTo(0, 0), .lineTo(100, 0), .lineTo(100, 100), .lineTo(0, 100), .closePath], rule: .nonzero)
        shape.box = CGRect(x: 0, y: 0, width: 100, height: 100)
        drawShape(ctx, shape, fill: Fill(color: .black), stroke: nil, fillGradient: g, strokeGradient: nil)
        let px = try #require(ctx.data).assumingMemoryBound(to: UInt8.self)
        func blue(_ x: Int, _ y: Int) -> Double {
            let at: Int = (y * size + x) * 4 + 2
            return Double(px[at]) / 255
        }
        return [blue(60, 50), blue(90, 50), blue(50, 60), blue(50, 90)]
    }
    let stops = [GradientStop(color: "#ff0000", location: 0), GradientStop(color: "#0000ff", location: 100)]
    func asks(_ g: Gradient, across: Double, down: Double, _ name: String) throws {
        let got = try reach(g.with(stops: stops))
        for (k, half) in [across, across, down, down].enumerated() {
            let want = min((k % 2 == 0 ? 10.5 : 40.5) / half, 1)
            #expect(abs(got[k] - want) < 0.03, "\(name), place \(k): \(got[k]), not \(want)")
        }
    }
    // Half the box is 50, so a radius of 40 is 20 points.
    try asks(Gradient(type: .radial), across: 50, down: 50, "a plain one")
    try asks(Gradient(type: .radial, radius: 40), across: 20, down: 20, "a small circle")
    try asks(Gradient(type: .radial, aspectRatio: 50), across: 50, down: 25, "an oval")
    try asks(Gradient(type: .radial, aspectRatio: 160, radius: 50), across: 25, down: 40, "a high oval")
    try asks(Gradient(type: .radial, angle: 90, aspectRatio: 50), across: 25, down: 50, "an oval turned a quarter")
    let old = try #require(parseGradient(["type": "radial", "angle": 0.0, "aspect_ratio": 160.0]))
    try asks(old, across: 80, down: 80, "a file of before")
}

/// `paint/radials.json`: what the importer keeps of a radial of another program,
/// and that the file we write of it says the same radial again. Rust twin:
/// `svg.rs::radials_of_other_programs_open`; the reference's:
/// `workspace_interpreter/tests/test_radials_open.py`.
@Test func radialsOfOtherProgramsOpen() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("paint/radials.json"))
    let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 15)
    for c in cases {
        let name = try #require(c["name"] as? String), body = try #require(c["svg"] as? String)
        let want = try #require(c["fields"] as? [String: Any])
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">\(body)</svg>")
        let ours = documentToSvg(doc).replacingOccurrences(of: #" jas:(fill|stroke)-gradient="[^"]*""#, with: "",
                                                           options: .regularExpression)
        #expect(!ours.contains("jas:fill-gradient") && !ours.contains("jas:stroke-gradient"), "\(name): the control")
        for (from, doc) in [("the file", doc), ("our own file of it", svgToDocument(ours))] {
            let elem = doc.getElement([0, 0])
            guard let g = c["on"] as? String == "stroke" ? elem.strokeGradient : elem.fillGradient else {
                Issue.record("\(name), \(from): no gradient"); continue
            }
            let got: [String: Double?] = [
                "radius": g.radius, "aspect_ratio": g.aspectRatio, "angle": g.angle,
                "center_x": g.centerX, "center_y": g.centerY, "focus_x": g.focusX, "focus_y": g.focusY]
            #expect(Set(got.keys) == Set(want.keys))
            for (key, value) in got {
                let said = (want[key] as? NSNumber)?.doubleValue
                #expect((value == nil) == (said == nil), "\(name), \(from): \(key) is \(String(describing: value))")
                #expect(abs((value ?? 0) - (said ?? 0)) < 1e-3, "\(name), \(from): \(key) is \(String(describing: value))")
            }
        }
    }
}

/// `paint/spreads.json`: what the importer keeps of a gradient of another program
/// that repeats or reflects, and that the file we write of it says the same one
/// again. Rust twin: `svg.rs::spreads_of_other_programs_open`; the reference's:
/// `workspace_interpreter/tests/test_spreads_open.py`.
@Test func spreadsOfOtherProgramsOpen() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("paint/spreads.json"))
    let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 19)
    func channels(_ hex: String) throws -> [Double] {
        let c = try #require(Color.fromHex(hex)).toRgba()
        return [c.0, c.1, c.2].map { ($0 * 255).rounded() }
    }
    for c in cases {
        let name = try #require(c["name"] as? String), body = try #require(c["svg"] as? String)
        let want = try #require(c["fields"] as? [String: Any]), stops = try #require(want["stops"] as? [[Any]])
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">\(body)</svg>")
        let ours = documentToSvg(doc).replacingOccurrences(of: #" jas:(fill|stroke)-gradient="[^"]*""#, with: "",
                                                           options: .regularExpression)
        #expect(!ours.contains("jas:fill-gradient") && !ours.contains("jas:stroke-gradient"), "\(name): the control")
        for (from, doc) in [("the file", doc), ("our own file of it", svgToDocument(ours))] {
            let elem = doc.getElement([0, 0])
            guard let g = c["on"] as? String == "stroke" ? elem.strokeGradient : elem.fillGradient else {
                Issue.record("\(name), \(from): no gradient"); continue
            }
            #expect(g.type.rawValue == want["type"] as? String, "\(name), \(from)")
            #expect(g.spreadMethod.rawValue == want["spread_method"] as? String, "\(name), \(from)")
            #expect(g.stops.count == stops.count, "\(name), \(from): \(g.stops)")
            for (stop, said) in zip(g.stops, stops) {
                let at = try #require((said[0] as? NSNumber)?.doubleValue), colour = try #require(said[1] as? String)
                #expect(abs(stop.location - at) < 1e-3, "\(name), \(from): \(stop.location), not \(at)")
                for (a, b) in zip(try channels(stop.color), try channels(colour)) {
                    #expect(abs(a - b) <= 1, "\(name), \(from): \(stop.color), not \(colour)")
                }
            }
            for (key, value) in [("angle", g.angle), ("radius", g.radius)] {
                guard let said = (want[key] as? NSNumber)?.doubleValue else { continue }
                #expect(abs(value - said) < 1e-3, "\(name), \(from): \(key) is \(value), not \(said)")
            }
        }
    }
}

/// Every way the Gradient panel edits a gradient changes what it names and
/// nothing else: a radial keeps its centre, its focus, its radius and its
/// spread. (Each of these built the gradient again from its parts, so a new
/// field would have been lost by the first edit of a stop.)
@Test func anEditOfAGradientKeepsWhereItStands() {
    let edits: [(key: String, value: Any, panel: [String: Any])] = [
        (gradientStopsKey, [["color": "#000000", "opacity": 100, "location": 0, "midpoint_to_next": 50],
                            ["color": "#ffffff", "opacity": 100, "location": 100, "midpoint_to_next": 50]], [:]),
        ("gradient_stop_opacity", 33.0, ["selected_stop_index": 1]),
        (gradientMidpointKey, 10.0, ["selected_midpoint_index": 0]),
        ("gradient_type", "linear", [:]), ("gradient_angle", 77.0, [:]), ("gradient_aspect_ratio", 45.0, [:]),
        ("gradient_method", "classic", [:]), ("gradient_dither", false, [:]), ("gradient_stroke_sub_mode", "within", [:]),
    ]
    let a = everyFieldSet()
    var b = a
    b.centerX = 0.1
    b.focusX = nil
    for (label, gradients) in [("one gradient", [a, a]), ("two gradients", [a, b])] {
        for e in edits {
            let shapes = gradients.enumerated().map { i, g in
                withFillGradient(Element.rect(Rect(x: Double(i) * 50, y: 0, width: 40, height: 30,
                                                   fill: Fill(color: .black))), fillGradient: g)
            }
            let model = Model(document: Document(layers: [Layer(name: "L", children: shapes)])
                .replacing(selection: [ElementSelection.all([0, 0]), ElementSelection.all([0, 1])]))
            let store = model.stateStore
            store.set("fill_on_top", true)
            store.set(e.key, e.value)
            store.initPanel("gradient_panel_content", defaults: e.panel)
            applyGradientPanelToSelection(store: store, controller: Controller(model: model), key: e.key)
            for (i, was) in gradients.enumerated() {
                let at = "\(label), \(e.key), member \(i)"
                guard let now = model.document.getElement([0, i]).fillGradient else {
                    Issue.record("\(at): no gradient left"); continue
                }
                #expect(now != was, "\(at): the edit did nothing, so this asks nothing")
                #expect((now.radius, now.centerX, now.centerY) == (was.radius, was.centerX, was.centerY), "\(at)")
                #expect(now.focusX == was.focusX && now.focusY == was.focusY, "\(at): the focus")
                #expect(now.spreadMethod == was.spreadMethod, "\(at): the spread")
            }
        }
    }
}

/// A radial that repeats, whose last stop is not at its edge: one length of it is
/// what the file says, so its circle ends at that stop. (No file of another program
/// makes one, as their last stop is where the length ends.) Rust twin:
/// `svg.rs::a_repeated_radial_whose_last_stop_is_short_is_saved_as_one_length`.
@Test func aRepeatedRadialWhoseLastStopIsShortIsSavedAsOneLength() throws {
    let g = Gradient(type: .radial, stops: [GradientStop(color: "#ffffff", location: 0), GradientStop(color: "#000000", location: 80)],
                     radius: 50, centerX: 0.5, centerY: 0.5, focusX: 0.4, focusY: 0.5, spreadMethod: .repeat)
    let rect = Element.rect(Rect(x: 0, y: 0, width: 75, height: 75, fill: Fill(color: .black), fillGradient: g))
    let svg = documentToSvg(Document(layers: [Layer(children: [rect])], artboards: []))
    let from = try #require(svg.range(of: "<radialGradient id=\"jas-g1\"")), to = try #require(svg.range(of: "</radialGradient>"))
    let said = String(svg[from.lowerBound..<to.upperBound])
    // The box is 100 pixels: focus 40, centre 50, radius 25. Four fifths of the way: centre 48, radius 20.
    for part in ["cx=\"48\"", "cy=\"50\"", "r=\"20\"", "fx=\"40\"", "spreadMethod=\"repeat\"", "offset=\"0\"", "offset=\"1\""] {
        #expect(said.contains(part), "\(part) in \(said)")
    }
}
