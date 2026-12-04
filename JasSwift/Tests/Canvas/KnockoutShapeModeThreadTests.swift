import CoreGraphics
import Foundation
import Testing
@testable import JasLib

// Row 419: knockout SHAPE mode (`_knockoutShapeOpaque`) was one process-global
// flag, set by `drawKnockoutLayers` around each knockout shape and read by every
// element paint (its colour, alpha and blend). Swift Testing paints on several
// threads at once, so a nested-opacity paint that ran inside another test's
// knockout window painted OPAQUE: jyh/jas #1270's Swift lane went red on
// `nestedContainerOpacitiesCompoundAsAProduct` with alpha 255 for 32. Shape mode
// is a property of ONE paint, so it must not reach a paint on another thread.

private let side = 8

/// Paint a black 8x8 rect at `opacity` and return the centre pixel's alpha.
private func paintAlpha(_ opacity: Double) -> Int {
    let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: side * side * 4)
    defer { buf.deallocate() }
    buf.initialize(repeating: 0, count: side * side * 4)
    let ctx = CGContext(
        data: buf, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    drawElement(ctx, .rect(Rect(x: 0, y: 0, width: 8, height: 8,
                                fill: Fill(color: Color(r: 0, g: 0, b: 0)), opacity: opacity)))
    return Int(buf[(4 * side + 4) * 4 + 3])
}

/// Deterministic, not a timing race: thread B ENTERS shape mode and waits; this
/// thread paints a 0.5-opacity rect while B is inside; then B is released. A
/// process-global flag paints that rect opaque (255); a scoped one leaves it at
/// half (128, +-2 for one 8-bit composite). The CONTROL is the same paint inside
/// shape mode on THIS thread, which must be opaque: it proves the scope works at
/// all, so a 128 above cannot come from a scope that does nothing.
@Test func aKnockoutShapeScopeOnAnotherThreadDoesNotReachThisPaint() throws {
    let entered = DispatchSemaphore(value: 0)
    let release = DispatchSemaphore(value: 0)
    let left = DispatchSemaphore(value: 0)
    // A DEDICATED thread, never a GCD queue (BrushRegistryLockTests says why).
    let other = Thread {
        withKnockoutShapeOpaque {
            entered.signal()
            _ = release.wait(timeout: .now() + .seconds(10))
        }
        left.signal()
    }
    other.start()
    try #require(entered.wait(timeout: .now() + .seconds(10)) == .success,
                 "thread B never entered shape mode")
    let whileOtherInside = paintAlpha(0.5)
    release.signal()
    try #require(left.wait(timeout: .now() + .seconds(10)) == .success,
                 "thread B never left shape mode")
    let ownScope = withKnockoutShapeOpaque { paintAlpha(0.5) }
    let after = paintAlpha(0.5)

    #expect(abs(whileOtherInside - 128) <= 2,
            "a paint on this thread while ANOTHER thread was in shape mode: alpha \(whileOtherInside), want ~128 (255 = the other thread's mode reached it)")
    #expect(ownScope == 255, "the control: inside shape mode on this thread the rect is opaque, got \(ownScope)")
    #expect(abs(after - 128) <= 2, "after both scopes: alpha \(after), want ~128 (the mode was not restored)")
}
