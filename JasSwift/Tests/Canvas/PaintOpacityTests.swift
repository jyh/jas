import AppKit
import Testing
@testable import JasLib

/// Row 542: `paint/opacity.json`, read from pixels. Rust's reader is in
/// `canvas/render.rs`.
@Test func aPaintIsAsOpaqueAsItSays() throws {
    let cases = try #require(readFixture("paint/opacity.json")["cases"] as? [[String: Any]])
    #expect(cases.count >= 30, "the corpus shrank")
    for c in cases {
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><g>\(try #require(c["svg"] as? String))</g></svg>")
        let n = 320
        let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                        space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
        drawElement(cg, try #require(doc.layers[0].children.first))
        let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
        let b = try #require(c["box"] as? [Int]), want = try #require(c["alpha"] as? Int)
        var most = 0
        for y in b[1]..<b[3] { for x in b[0]..<b[2] { most = max(most, Int(px[(y * n + x) * 4 + 3])) } }
        #expect(abs(most - want) <= 2, "\(c["name"] ?? ""): \(most), want \(want)")
    }
}

/// What the table cannot hold, as it needs a brush library or a width profile:
/// a brush and a varying width are the stroke too.
@Test func aBrushAndAVaryingWidthAreAsOpaqueAsTheirStroke() {
    func most(_ p: Path) -> Int {
        let n = 100
        guard let cg = CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                 space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return -1 }
        drawElement(cg, .path(p))
        guard let px = cg.data?.bindMemory(to: UInt8.self, capacity: n * n * 4) else { return -1 }
        return (0..<n * n).map { Int(px[$0 * 4 + 3]) }.max() ?? -1
    }
    let d: [PathCommand] = [.moveTo(20, 50), .lineTo(80, 50)]
    let width = [StrokeWidthPoint(t: 0, widthLeft: 7, widthRight: 7), StrokeWidthPoint(t: 1, widthLeft: 7, widthRight: 7)]
    withCanvasBrushRegistry {
        setCanvasBrushLibraries(["t": ["brushes": [["slug": "fat", "type": "calligraphic", "angle": 0.0, "roundness": 100.0, "size": 14.0]]]])
        defer { setCanvasBrushLibraries([:]) }
        for (opacity, want) in [(1.0, 255), (0.5, 128)] {
            let s = Stroke(color: Color(r: 0, g: 0, b: 0), width: 1, opacity: opacity)
            #expect(abs(most(Path(d: d, fill: nil, stroke: s, strokeBrush: "t/fat", fillRule: .nonzero)) - want) <= 2, "a brush at \(opacity)")
            #expect(abs(most(Path(d: d, fill: nil, stroke: s, widthPoints: width, fillRule: .nonzero)) - want) <= 2, "a varying width at \(opacity)")
        }
    }
}

private func readFixture(_ rel: String) throws -> [String: Any] {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures/" + rel))
    return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}
