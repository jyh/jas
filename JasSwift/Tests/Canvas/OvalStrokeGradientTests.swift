import CoreGraphics
import Testing
@testable import JasLib

/// CANVAS.md, On a stroke: an oval gradient lies on its element at every zoom
/// and in every place of the view, and the element's blend mode counts. Rust:
/// `an_oval_gradient_on_a_stroke_lies_on_its_element_in_a_zoomed_view` and
/// `an_oval_gradient_on_a_stroke_is_blended`.
struct OvalStrokeGradientTests {
    private func bitmap() -> CGContext {
        let cg = CGContext(data: nil, width: 16, height: 8, bitsPerComponent: 8, bytesPerRow: 64,
                           space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        // y down, as the canvas has it.
        cg.translateBy(x: 0, y: 8)
        cg.scaleBy(x: 1, y: -1)
        return cg
    }

    private func rgba(_ cg: CGContext, _ x: Int, _ y: Int) -> [UInt8] {
        let px = cg.data!.assumingMemoryBound(to: UInt8.self)
        return (0..<4).map { px[y * 64 + x * 4 + $0] }
    }

    /// A line with an oval gradient on it, red all over.
    private func ovalLine(_ mode: BlendMode) -> Element {
        return .line(Line(x1: 0, y1: 2, x2: 4, y2: 2, stroke: Stroke(color: .black, width: 4), blendMode: mode,
                          strokeGradient: Gradient(type: .radial, aspectRatio: 50, stops: [
                              GradientStop(color: "#ff0000", opacity: 100, location: 0, midpointToNext: 50),
                              GradientStop(color: "#ff0000", opacity: 100, location: 100, midpointToNext: 50)])))
    }

    @Test func itLiesOnItsElementInAZoomedView() {
        let cg = bitmap()
        cg.translateBy(x: 8, y: 0)
        cg.scaleBy(x: 2, y: 2)
        drawElement(cg, ovalLine(.normal))
        #expect(String((0..<16).map { rgba(cg, $0, 6)[3] > 127 ? "#" : "." }) == "........########")
    }

    @Test func itIsBlended() {
        for (mode, want) in [(BlendMode.normal, [255, 0, 0, 255]), (.multiply, [0, 0, 0, 255])] as [(BlendMode, [UInt8])] {
            let cg = bitmap()
            drawElement(cg, .rect(Rect(x: 0, y: 0, width: 8, height: 8, fill: Fill(color: Color.fromHex("#0000ff")!))))
            drawElement(cg, ovalLine(mode))
            #expect(rgba(cg, 2, 2) == want, "\(mode)")
        }
    }
}
