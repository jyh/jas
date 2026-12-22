import Foundation
import Testing
@testable import JasLib

/// What a Brushes-panel tile draws, against the corpus that the reference's own
/// brush algorithms made (`scripts/gen_brush_preview_fixture.py`); Rust's
/// `brush_preview::tests::the_shared_previews` draws the same cases.
@Suite struct BrushPreviewTests {
    private func near(_ got: [[[Double]]], _ want: Any?) -> Bool {
        guard let want = want as? [[[Double]]], want.count == got.count else { return false }
        return zip(got, want).allSatisfy { g, w in
            g.count == w.count && zip(g, w).allSatisfy { abs($0[0] - $1[0]) < 0.011 && abs($0[1] - $1[1]) < 0.011 }
        }
    }

    @Test func theSharedPreviews() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("brush_preview/previews.json"))
        let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(corpus["box"] as? [Double] == [BrushPreview.box.width, BrushPreview.box.height].map(Double.init))
        let cases = try #require(corpus["cases"] as? [[String: Any]])
        #expect(cases.count >= 23)
        for c in cases {
            let name = try #require(c["name"] as? String)
            let got = BrushPreview(try #require(c["brush"] as? [String: Any]))
            guard let want = c["expected"] as? [String: Any] else {
                #expect(got == nil, "\(name): a drawing where there is none")
                continue
            }
            guard let got else { Issue.record("\(name): no drawing"); continue }
            #expect(near(got.polygons, want["polygons"]), "\(name): polygons \(got.polygons)")
            #expect(near(got.lines, want["lines"]), "\(name): lines \(got.lines)")
            if !got.lines.isEmpty {
                #expect(abs(got.lineWidth - (want["line_width"] as? Double ?? -1)) < 1e-3, "\(name): \(got.lineWidth)")
                #expect(abs(got.opacity - (want["opacity"] as? Double ?? -1)) < 1e-3, "\(name): \(got.opacity)")
            }
        }
    }
}
