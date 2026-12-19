import AppKit
import Testing
@testable import JasLib

/// `paint/strokes.json`, read from pixels: a stroke looks as the Stroke panel
/// says, on every kind of shape. Rust's readers are in `canvas/render.rs` and
/// `ffi_paint.rs`.
@MainActor @Test func aStrokeLooksAsThePanelSays() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let corpus = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/strokes.json"))) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]]), brushes = try #require(corpus["brushes"] as? [String: Any])
    #expect(cases.count >= 42, "the corpus shrank")
    let wrong = try withCanvasBrushRegistry {
        let before = canvasBrushLibrariesSnapshot()
        setCanvasBrushLibraries(brushes)
        defer { setCanvasBrushLibraries(before) }
        return try cases.compactMap { c -> String? in
            func pixels(_ body: String) throws -> [UInt8] {
                let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><g>\(body)</g></svg>")
                let n = 300, srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
                let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                                space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
                cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
                try withCanvasRefResolver(DocResolver(doc)) { drawElement(cg, try #require(doc.layers[0].children.first)) }
                let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
                return Array(UnsafeBufferPointer(start: px, count: n * n * 4))
            }
            let a = try pixels(#require(c["drawn"] as? String)), b = try pixels(#require(c["same_as"] as? String))
            let inked = stride(from: 3, to: b.count, by: 4).filter { b[$0] > 0 }.count
            let near = c["curved"] as? Bool == true ? 140 : 2
            let off = stride(from: 0, to: a.count, by: 4).filter { i in (0..<4).contains { abs(Int(a[i + $0]) - Int(b[i + $0])) > near } }.count
            return inked >= 50 && off == 0 ? nil : "\(c["name"] ?? ""): \(off) pixels differ of \(inked) inked"
        }
    }
    #expect(wrong.isEmpty, "\(wrong.count) wrong:\n\(wrong.joined(separator: "\n"))")
}
