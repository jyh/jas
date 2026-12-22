import Testing
import Foundation
@testable import JasLib

/// A value that rounds to zero at six decimals is written `0.0`, never `-0.0`
/// (the shear gesture case's translation came out as -0.0 on the Windows lane
/// and 0.0 on macOS). Mirrors Rust's
/// `a_value_that_rounds_to_zero_is_written_without_a_sign`, through the
/// public writer because `fmt` is private.
@Test func aValueThatRoundsToZeroIsWrittenWithoutASign() {
    for v in [-0.0, -1e-9, -4e-7] {
        let doc = Document(layers: [Layer(children: [.rect(Rect(x: v, y: 0, width: 1, height: 1))])])
        let json = documentToTestJson(doc)
        #expect(json.contains("\"x\":0.0"), "x = \(v): \(json)")
        #expect(!json.contains("-0.0"), "x = \(v): \(json)")
    }
    // Control: a value past the precision keeps its sign.
    let doc = Document(layers: [Layer(children: [.rect(Rect(x: -6e-7, y: 0, width: 1, height: 1))])])
    #expect(documentToTestJson(doc).contains("\"x\":-0.000001"))
}

@Test func canonicalJsonFloatCorpus() throws {
    let thisFile = #filePath
    let root = (((((thisFile as NSString).deletingLastPathComponent as NSString)
        .deletingLastPathComponent as NSString)
        .deletingLastPathComponent as NSString)
        .appendingPathComponent("../test_fixtures") as NSString)
        .standardizingPath
    let path = (root as NSString).appendingPathComponent("algorithms/canonical_json_float.json")
    let data = try Data(contentsOf: URL(fileURLWithPath: path))
    let file = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let vectors = try #require(file["vectors"] as? [[String: Any]])
    #expect(!vectors.isEmpty)
    for v in vectors {
        let name = v["name"] as? String ?? "?"
        let input = try #require(v["input"] as? Double, "vector \(name): input")
        let canonical = try #require(v["canonical"] as? String, "vector \(name): canonical")
        let doc = Document(layers: [Layer(children: [.rect(Rect(x: input, y: 0, width: 1, height: 1))])])
        let out = documentToTestJson(doc)
        #expect(out.contains("\"x\":\(canonical),"), "vector \(name): expected \"x\":\(canonical) in \(out)")
        #expect(!out.contains(":-0.0,"), "vector \(name): unexpected :-0.0, in \(out)")
    }
}
@Test func parseColorMissingOrWrongTypeAlphaIsOpaque() {
    // Gradient stop with missing `a` stays opaque on round-trip.
    let gradJson = """
    {"layers":[{"children":[{"fill":null,"fill_gradient":{"angle":0.0,"aspect_ratio":100.0,"dither":false,"method":"classic","nodes":[],"stops":[{"color":{"b":0.0,"g":0.0,"r":1.0,"space":"rgb"},"location":0.0,"midpoint_to_next":50.0,"opacity":100.0},{"color":{"a":0.0,"b":1.0,"g":0.0,"r":0.0,"space":"rgb"},"location":100.0,"midpoint_to_next":50.0,"opacity":100.0}],"stroke_sub_mode":"within","type":"linear"},"height":10.0,"locked":false,"name":null,"opacity":1.0,"rx":0.0,"ry":0.0,"stroke":null,"transform":null,"type":"rect","visibility":"preview","width":10.0,"x":0.0,"y":0.0}],"locked":false,"name":null,"opacity":1.0,"transform":null,"type":"layer","visibility":"preview"}],"selected_layer":0,"selection":[]}
    """
    let gdoc = testJsonToDocument(gradJson)
    #expect(documentToTestJson(gdoc).contains("\"a\":1.0,\"b\":0.0,\"g\":0.0,\"r\":1.0"))

    // All three colour spaces on a Fill: missing `a`, wrong-typed `a`, and explicit `"a": 0` control.
    let cases: [(String, String)] = [
        ("rgb", "\"b\":0.6,\"g\":0.4,\"r\":0.2,\"space\":\"rgb\""),
        ("hsb", "\"b\":0.8,\"h\":120.0,\"s\":0.5,\"space\":\"hsb\""),
        ("cmyk", "\"c\":0.1,\"k\":0.4,\"m\":0.2,\"space\":\"cmyk\",\"y\":0.3"),
    ]
    for (space, fields) in cases {
        for (label, extra, want) in [
            ("missing", "", 1.0),
            ("string", ",\"a\":\"bad\"", 1.0),
            ("bool", ",\"a\":false", 1.0),
            ("control_zero", ",\"a\":0.0", 0.0),
        ] {
            let j = """
            {"layers":[{"children":[{"fill":{"color":{\(fields)\(extra)},"opacity":1.0},"height":10.0,"locked":false,"name":null,"opacity":1.0,"rx":0.0,"ry":0.0,"stroke":null,"transform":null,"type":"rect","visibility":"preview","width":10.0,"x":0.0,"y":0.0}],"locked":false,"name":null,"opacity":1.0,"transform":null,"type":"layer","visibility":"preview"}],"selected_layer":0,"selection":[]}
            """
            let doc = testJsonToDocument(j)
            guard case .rect(let r) = doc.layers[0].children[0], let fill = r.fill else {
                Issue.record("\(space)/\(label): expected rect with fill"); continue
            }
            #expect(fill.color.alpha == want, "\(space)/\(label): got alpha \(fill.color.alpha)")
        }
    }
}
