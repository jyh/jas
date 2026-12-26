import Foundation
import Testing
@testable import JasLib

/// Shared Item 282 corpus (`test_fixtures/svg_css/isolation_blending.json`).
@Test func svgIsolationBlendingCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(
        contentsOf: root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("svg_css/isolation_blending.json")
    )
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    #expect(cases.count >= 27)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = try #require(c["svg"] as? String)
        let wantUnread = try #require(c["expect_unread"] as? [String])
        let mustContain = try #require(c["expect_saved_contains"] as? [String])
        let mustNotContain = try #require(c["expect_saved_not_contains"] as? [String])
        #expect(svgUnreadParts(svg) == wantUnread, "\(name): unread mismatch")
        let saved = documentToSvg(svgToDocument(svg))
        #expect(svgUnreadParts(saved).isEmpty, "\(name): saved SVG produced unread")
        for needle in mustContain {
            #expect(saved.contains(needle), "\(name): missing \(needle)")
        }
        for needle in mustNotContain {
            #expect(!saved.contains(needle), "\(name): unexpected \(needle)")
        }
    }
}
