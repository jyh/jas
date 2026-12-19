import AppKit
import Testing
@testable import JasLib

/// `paint/scaled_shapes.json`, read from pixels: what the Scale tool leaves is
/// the same drawing, scaled. Rust's reader is in `canvas/render.rs`. On the main
/// thread, as the app draws: a debug build takes 70 KB of stack for each nested
/// thing, and another thread has 512.
@MainActor @Test func aShapeUnderAScaleOfItsOwnIsDrawn() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let corpus = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/scaled_shapes.json"))) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 38, "the corpus shrank")
    for c in cases {
        func open(_ body: String) -> Document {
            svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><defs>\(c["defs"] as? String ?? "")</defs><g>\(body)</g></svg>")
        }
        func pixels(_ body: String) throws -> [UInt8] {
            let doc = open(body)
            var elem = try #require(doc.layers[0].children.first)
            if let artwork = c["mask"] as? String { elem = withMask(elem, mask: Mask(subtreeElement: open(artwork).getElement([0, 0]))) }
            if let inside = c["child_mask"] as? String, let same = c["same_mask"] as? String {
                let by = { (e: Element, artwork: String) in withMask(e, mask: Mask(subtreeElement: open(artwork).getElement([0, 0]))) }
                if case .live(.transformed(var t)) = elem { t.child = by(t.child, inside); elem = .live(.transformed(t)) } else { elem = by(elem, same) }
            }
            let n = 300, srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
            let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                            space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
            cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
            withCanvasRefResolver(DocResolver(doc)) { drawElement(cg, elem) }
            let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
            return Array(UnsafeBufferPointer(start: px, count: n * n * 4))
        }
        let a = try pixels(#require(c["scaled"] as? String)), b = try pixels(#require(c["same_as"] as? String))
        let inked = stride(from: 3, to: b.count, by: 4).filter { b[$0] > 0 }.count
        let off = zip(a, b).filter { abs(Int($0) - Int($1)) > 2 }.count
        #expect(inked >= 50 && off == 0, "\(c["name"] ?? ""): \(off) bytes differ, \(inked) pixels inked")

        // On the printed page too. A twin that is a live shape is not printed yet.
        let name = c["name"] as? String ?? ""
        let p = try printed(open(#require(c["scaled"] as? String))), q = try printed(open(#require(c["same_as"] as? String)))
        let shown = q.contains { $0 != 0 }
        if ["a_compound_shape_kept", "a_shape_that_crosses_itself_kept"].contains(name) {
            #expect(!shown, "\(name): its twin is printed now, so compare them")
            continue
        }
        let far = zip(p, q).filter { abs(Int($0) - Int($1)) > 2 }.count
        #expect(shown && far == 0, "\(name), printed: \(far) bytes differ")
    }
}
