import CoreGraphics
import Foundation
import Testing
@testable import JasLib

/// Row 203: the canvas paints live geometry at the store's
/// `boolean_precision`, as the web's `render::render` does and the engine's
/// frame does (Rust `a_frame_paints_live_geometry_at_the_stores_boolean_precision`).
/// `draw(_:)` installs it with `withCanvasPaintPrecision`; these arms drive
/// that scope. A live union of two ELLIPSES (curves, so the flattening depends
/// on the precision; rects would not) gives different pixels at a coarse
/// precision than at the default, and the default again gives the default
/// pixels.

private let size = 120

private func renderBytes(_ elem: Element, precision: Double? = nil) -> [UInt8] {
    let bytes = size * size * 4
    let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: bytes)
    defer { buf.deallocate() }
    buf.initialize(repeating: 0, count: bytes)
    let ctx = CGContext(
        data: buf, width: size, height: size,
        bitsPerComponent: 8, bytesPerRow: size * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
    if let precision {
        withCanvasPaintPrecision(precision) { drawElement(ctx, elem) }
    } else {
        drawElement(ctx, elem)
    }
    return Array(UnsafeBufferPointer(start: buf, count: bytes))
}

private let union = Element.live(.compoundShape(CompoundShape(
    operation: .union,
    operands: [.ellipse(Ellipse(cx: 40, cy: 60, rx: 35, ry: 35)),
               .ellipse(Ellipse(cx: 80, cy: 60, rx: 35, ry: 35))],
    name: nil,
    fill: Fill(color: Color(r: 0, g: 0, b: 0)))))

@Test func theCanvasPaintsLiveGeometryAtTheInstalledPrecision() {
    let atDefault = renderBytes(union, precision: DEFAULT_PRECISION)
    #expect(atDefault.contains { $0 != 0 }, "POSITIVE CONTROL: the union must paint")
    let coarse = renderBytes(union, precision: 8.0)
    #expect(coarse != atDefault, "a coarse precision paints different pixels")
    #expect(renderBytes(union, precision: DEFAULT_PRECISION) == atDefault,
            "the control: the default again paints the default pixels")
}

@Test func theCanvasPaintPrecisionReadsTheStoresBooleanPrecision() {
    let store = StateStore()
    #expect(canvasPaintPrecision(store: store) == DEFAULT_PRECISION, "absent, the default")
    store.set("boolean_precision", 0.5)
    #expect(canvasPaintPrecision(store: store) == 0.5)
}

/// What one paint leaves out, and how finely it flattens, is nothing to a drawing
/// made on another thread meanwhile. Both were one variable of the process, and a
/// live copy was missing in one run of `paint/faded.json`.
@Test func aPaintKeepsItsCullAndItsPrecisionToItself() {
    let square = Element.rect(Rect(x: 20, y: 20, width: 40, height: 40, fill: Fill(color: .black)))
    let alone = [renderBytes(square), renderBytes(union)]
    var here: [[UInt8]] = [], there: [[UInt8]] = []
    let far = CGRect(x: 5000, y: 5000, width: 10, height: 10)
    withCanvasCull(dirtyDoc: far, docToDevice: .identity) {
        withCanvasPaintPrecision(8) {
            here = [renderBytes(square), renderBytes(union)]
            let done = DispatchSemaphore(value: 0)
            let other = Thread {
                there = [renderBytes(square), renderBytes(union)]
                done.signal()
            }
            other.start()
            done.wait()
        }
    }
    let after = [renderBytes(square), renderBytes(union)]
    let left = !here[0].contains { $0 != 0 }, coarse = here[1] != alone[1]
    #expect(left, "control: this paint leaves the square out")
    #expect(coarse, "control: this paint is coarse")
    let square2 = there[0] == alone[0], union2 = there[1] == alone[1], back = after == alone
    #expect(square2, "the other thread's square was left out")
    #expect(union2, "the other thread's union was coarse")
    #expect(back, "both went back")
}
