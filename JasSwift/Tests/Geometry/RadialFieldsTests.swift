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

/// A radial is a circle on the middle of the box, as wide as its two numbers
/// say together, and one from a file of before is as wide as it was. Read from
/// the canvas: along the middle row from the centre, the colour goes from red to
/// blue as the distance goes from nothing to the radius.
@Test func aRadialsCircleIsAsWideAsItsNumbersSay() throws {
    let size = 100
    func reach(_ g: Gradient) throws -> [Double] {
        let ctx = try #require(CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: size * 4,
                                         space: CGColorSpaceCreateDeviceRGB(),
                                         bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        var shape = ShapeOutline([.moveTo(0, 0), .lineTo(100, 0), .lineTo(100, 100), .lineTo(0, 100), .closePath], rule: .nonzero)
        shape.box = CGRect(x: 0, y: 0, width: 100, height: 100)
        drawShape(ctx, shape, fill: Fill(color: .black), stroke: nil, fillGradient: g, strokeGradient: nil)
        let px = try #require(ctx.data).assumingMemoryBound(to: UInt8.self)
        // The part of the way to blue, ten and forty points from the centre.
        func blue(_ x: Int) -> Double {
            let at: Int = (50 * size + x) * 4 + 2
            return Double(px[at]) / 255
        }
        return [blue(60), blue(90)]
    }
    let stops = [GradientStop(color: "#ff0000", location: 0), GradientStop(color: "#0000ff", location: 100)]
    // Half the box is 50, so a radius of 40 is 20 points.
    for (radius, aspect, points) in [(100.0, 100.0, 50.0), (40.0, 100.0, 20.0), (100.0, 160.0, 80.0), (50.0, 160.0, 40.0)] {
        let got = try reach(Gradient(type: .radial, aspectRatio: aspect, stops: stops, radius: radius))
        for (x, share) in zip([10.5, 40.5], got) {
            #expect(abs(share - min(x / points, 1)) < 0.02, "radius \(radius), aspect \(aspect), at \(x): \(share)")
        }
    }
    let old = try #require(parseGradient(["type": "radial", "angle": 0.0, "aspect_ratio": 160.0]))
    let got = try reach(old.with(stops: stops))
    #expect(abs(got[1] - 40.5 / 80) < 0.02, "a file of before: \(got)")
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
