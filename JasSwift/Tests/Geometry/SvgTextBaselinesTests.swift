import Foundation
import Testing
@testable import JasLib

/// Item 295: per-run `dominant-baseline` at each run's own `font-size`, and
/// additive nested `baseline-shift` across `<tspan>`, `<a>`, and `<textPath>`.
@Test func svgTextBaselinesAddCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(
        contentsOf: root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("svg_css/text_baselines_add.json")
    )
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 18)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let got = documentToTestJson(svgToDocument(try #require(c["svg"] as? String)))
        let want = documentToTestJson(svgToDocument(try #require(c["twin"] as? String)))
        #expect(got == want, "\(name)")
    }
}
