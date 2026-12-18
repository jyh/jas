import CoreGraphics
import Foundation
import Testing
@testable import JasLib

/// Where the canvas draws each line of a text (TYPE_TOOL.md "Where the lines and
/// the caret are"), read from PIXELS: every letter is an H, so the lowest ink of
/// a line is its baseline. The places are the caret's, which
/// `theCaretStandsByItsLetter` reads from the shared corpus; this is that the
/// drawing is there too.

private let pxPerPt = 4.0
private let size = 320

/// The lowest ink of each line, in points down the page.
private func baselines(_ elem: Element) -> [Double] {
    var buf = [UInt8](repeating: 0, count: size * size * 4)
    buf.withUnsafeMutableBytes { raw in
        let ctx = CGContext(data: raw.baseAddress, width: size, height: size, bitsPerComponent: 8, bytesPerRow: size * 4,
                            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.scaleBy(x: CGFloat(pxPerPt), y: CGFloat(pxPerPt))
        drawElement(ctx, elem)
    }
    // The bitmap's rows go down where the page's y goes up here.
    let ink = (0..<size).map { down in
        let row = size - 1 - down
        return (0..<size).contains { buf[(row * size + $0) * 4 + 3] > 127 }
    }
    return (0..<size - 1).filter { ink[$0] && !ink[$0 + 1] }.map { Double($0 + 1) / pxPerPt }
}

@Test func theCanvasDrawsEachLineOnItsBaseline() {
    func text(_ leading: String, _ shift: String, _ bold: Bool) -> Element {
        .text(Text(x: 4, y: 6, tspans: bold ? [Tspan(id: 0, content: "H\n", fontWeight: "bold"), Tspan(id: 1, content: "H")] : [Tspan(id: 0, content: "H\nH")],
                   fontFamily: "Helvetica", fontSize: 20, baselineShift: shift, lineHeight: leading, fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    }
    // The first 0.8 of 20 under 6, whatever the leading; a superscript's letters
    // are 14 high and 7 up, and its automatic leading is 120 percent of 14.
    for (leading, shift, want) in [("", "", [22.0, 46]), ("50pt", "", [22, 72]), ("18pt", "", [22, 40]),
                                   ("", "super", [15, 31.8]), ("50pt", "super", [15, 65]), ("", "3pt", [19, 43])] {
        for bold in [false, true] {
            let got = baselines(text(leading, shift, bold))
            #expect(got.count == 2 && zip(got, want).allSatisfy { abs($0 - $1) <= 0.3 },
                    "leading \(leading.isEmpty ? "auto" : leading) \(shift) \(bold ? "styled" : "flat"): \(got), not \(want)")
        }
    }
}
