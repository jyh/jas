import Foundation
import Testing
@testable import JasLib

/// `text_session/no_break_lines.json`: where lines end when letters have No
/// Break, from the pieces of an area text to its lines. Rust's arm is
/// `no_line_ends_between_letters_with_no_break`.
@Test func noLineEndsBetweenLettersWithNoBreak() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures/text_session/no_break_lines.json"))
    let cases = try #require((try JSONSerialization.jsonObject(with: data) as? [String: Any])?["cases"] as? [[String: Any]])
    #expect(cases.count >= 18)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let tspans = try #require(c["pieces"] as? [[String: Any]]).map { p -> Tspan in
            var t = Tspan.defaultTspan()
            if let m = p["marker"] as? [String: Any] {
                t.jasRole = "paragraph"
                t.textAlign = m["align"] as? String
                t.jasHyphenate = m["hyphenate"] as? Bool
            } else {
                t.content = p["text"] as? String ?? ""
                t.jasNoBreak = p["held"] as? Bool
            }
            return t
        }
        let content = tspans.map(\.content).joined()
        let letters = Array(content)
        let segs = buildParagraphSegments(tspans: tspans, content: content, isArea: true)
        let l = layoutTextWithParagraphs(content, maxWidth: try #require(jsonNumber(c["width"])), fontSize: 10,
                                         paragraphs: segs, measure: { Double($0.count) * 10 })
        #expect(l.lines.map { [$0.start, $0.end] } == c["lines"] as? [[Int]], "\(name)")
        #expect(l.lines.indices.filter { l.lines[$0].trailingHyphen } == c["hyphens"] as? [Int] ?? [], "\(name)")
        if let want = c["rights"] as? [Double] {
            let got = l.lines.map { line in
                l.glyphs[line.glyphStart..<line.glyphEnd]
                    .last { $0.idx < letters.count && !letters[$0.idx].isWhitespace }?.right ?? 0
            }
            #expect(zip(got, want).allSatisfy { abs($0 - $1) < 1e-6 } && got.count == want.count, "\(name): \(got)")
        }
    }
}
