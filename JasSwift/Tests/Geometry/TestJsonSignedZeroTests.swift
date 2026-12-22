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
