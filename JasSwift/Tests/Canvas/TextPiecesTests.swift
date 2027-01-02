import Foundation
import Testing
@testable import JasLib

/// `text_pieces/looks.json`: how a piece of a text is drawn where it says something of
/// its own (TEXT.md). Rust's reader is in `algorithms/text_runs.rs`.
@Test func aPieceIsDrawnAsTheSharedCasesSay() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: root.appendingPathComponent("test_fixtures/text_pieces/looks.json"))) as? [String: Any])
    let cases = try #require(data["cases"] as? [[String: Any]])
    #expect(cases.count >= 24)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let said = try #require(c["text"] as? [String: String]), own = try #require(c["piece"] as? [String: Any])
        func n(_ key: String) -> Double? { (own[key] as? NSNumber)?.doubleValue }
        let v = Text(x: 0, y: 0, content: "ab", fontFamily: "Helvetica", fontSize: 20,
                     baselineShift: said["baseline_shift"] ?? "", letterSpacing: said["letter_spacing"] ?? "",
                     horizontalScale: said["horizontal_scale"] ?? "", verticalScale: said["vertical_scale"] ?? "",
                     kerning: said["jas_kerning_mode"] ?? "")
        let t = Tspan(baselineShift: n("baseline_shift"), fontSize: n("font_size"),
                      jasKerningMode: own["jas_kerning_mode"] as? String, jasScript: own["jas_script"] as? String,
                      horizontalScale: n("horizontal_scale"), verticalScale: n("vertical_scale"), letterSpacing: n("letter_spacing"))
        let (k, lineDown) = parseBaselineShift(v.baselineShift, fontSize: 20)
        let size = RangeFace(t, of: v, sizeScale: k).size, scale = pieceScale(v, t)
        let got = ["size": size, "down": pieceDown(t, text: 20, lineDown: lineDown), "h": scale.h, "v": scale.v,
                   "spacing": pieceSpacing(t, size: size, tracking: letterSpacingPx(v.letterSpacing, "", fontSize: 20 * k),
                                           kerning: letterSpacingPx("", v.kerning, fontSize: 20 * k))]
        for (key, n) in got {
            let want = try #require((c[key] as? NSNumber)?.doubleValue, "\(name): \(key)")
            #expect(abs(n - want) < 1e-9, "\(name): \(key) is \(n), want \(want)")
        }
    }
}
