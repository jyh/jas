import Foundation
import Testing
@testable import JasLib

/// Item 292: inner `dx`/`dy` on a tspan replaces an outer `dx`/`dy` on the
/// text or enclosing tspan, while preserving the text's `dominant-baseline` offset.
@Test func svgTextFirstShiftCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(
        contentsOf: root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("svg_css/text_first_shift.json")
    )
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 19)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name)")
    }
}
