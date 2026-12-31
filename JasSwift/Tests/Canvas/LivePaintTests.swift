import CoreGraphics
import Foundation
import Testing
@testable import JasLib

/// How the canvas draws live geometry, and what one paint keeps to itself.

private let size = 120

private func renderBytes(_ elem: Element) -> [UInt8] {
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
    drawElement(ctx, elem)
    return Array(UnsafeBufferPointer(start: buf, count: bytes))
}

private let union = Element.live(.compoundShape(CompoundShape(
    operation: .union,
    operands: [.ellipse(Ellipse(cx: 40, cy: 60, rx: 35, ry: 35)),
               .ellipse(Ellipse(cx: 80, cy: 60, rx: 35, ry: 35))],
    name: nil,
    fill: Fill(color: Color(r: 0, g: 0, b: 0)))))

/// A live shape is drawn with its curves: pixel for pixel what Expand leaves.
@Test func aLiveUnionOfDiscsIsDrawnAsWhatExpandLeaves() {
    guard case .live(.compoundShape(let compound)) = union, let path = compound.expand(NullResolver()).first,
          case .path(let p) = path else { Issue.record("one path"); return }
    #expect(p.d.contains { if case .curveTo = $0 { return true } else { return false } })
    let live = renderBytes(union)
    #expect(live.contains { $0 != 0 }, "POSITIVE CONTROL: the union must paint")
    #expect(live == renderBytes(path))
}

/// What one paint leaves out is nothing to a drawing made on another thread
/// meanwhile. It was one variable of the process, and a live copy was missing
/// in one run of `paint/faded.json`.
@Test func aPaintKeepsItsCullToItself() {
    let square = Element.rect(Rect(x: 20, y: 20, width: 40, height: 40, fill: Fill(color: .black)))
    let alone = renderBytes(square)
    var here: [UInt8] = [], there: [UInt8] = []
    let far = CGRect(x: 5000, y: 5000, width: 10, height: 10)
    withCanvasCull(dirtyDoc: far, docToDevice: .identity) {
        here = renderBytes(square)
        let done = DispatchSemaphore(value: 0)
        let other = Thread {
            there = renderBytes(square)
            done.signal()
        }
        other.start()
        done.wait()
    }
    let left = !here.contains { $0 != 0 }, whole = there == alone, back = renderBytes(square) == alone
    #expect(left, "control: this paint leaves the square out")
    #expect(whole, "the other thread's square was left out")
    #expect(back, "it went back")
}
