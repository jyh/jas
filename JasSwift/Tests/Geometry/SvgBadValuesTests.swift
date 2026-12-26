import Foundation
import Testing
@testable import JasLib

/// Shared Item 287 corpus (`test_fixtures/svg_css/bad_values.json`).
@Test func svgBadValuesCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(
        contentsOf: root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("svg_css/bad_values.json")
    )
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 20)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name)")
    }
}
