import CoreGraphics
import Foundation
import Testing
@testable import JasLib

/// ⛔⛔ THE `clipIn` AND `clipOut` MASK ARMS WERE INERT IN THE SHIPPED SWIFT
/// RENDERER — the same shipped defect family jas_dioxus repaired on
/// 2026-08-30, alive in JasSwift until 2026-08-31.
///
/// Both arms set the composite blend mode on the context (`.destinationIn` /
/// `.destinationOut`) and then called ``drawElement``, whose
/// ``drawElementBody`` sets the blend mode from the element's OWN blend mode
/// as one of its first acts. **The operation was clobbered before a single
/// pixel landed**, so the mask artwork painted itself normally over the
/// element body instead of compositing against it — and on an opaque body
/// that is indistinguishable from no mask at all.
///
/// MEASURED before the repair, both arms: `########........` where the laws
/// say `####............` (clipIn) and `....####........` (clipOut).
///
/// 🔑 WHY IT SURVIVED, and why these fixtures look the way they do: the mask
/// arms were only ever exercised with artwork that COVERS what it masks, and
/// for full-coverage opaque artwork `.destinationIn` and `.normal` leave the
/// same alpha. The defect needs artwork covering only PART of the body to be
/// visible at all — the same discriminating shape jas_dioxus's fixtures use.
///
/// These are the Swift twins of jas_dioxus's
/// `a_luminance_mask_erases_where_the_artwork_is_absent` and
/// `an_inverted_mask_erases_where_the_artwork_is`
/// (`jas_dioxus/src/canvas/render.rs`), on the same input and pinned to the
/// same row pattern, because the prime directive is exact functional
/// equivalence across the active ports.
///
/// Pixel tests because the composite operation is CGContext state, observable
/// only through what survives it.

private let bmpW = 16, bmpH = 8

private func makeBitmap() -> (CGContext, UnsafeMutablePointer<UInt8>) {
    let bytes = bmpW * bmpH * 4
    let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: bytes)
    buf.initialize(repeating: 0, count: bytes)
    let ctx = CGContext(
        data: buf, width: bmpW, height: bmpH,
        bitsPerComponent: 8, bytesPerRow: bmpW * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
    return (ctx, buf)
}

private func rowPattern(_ buf: UnsafeMutablePointer<UInt8>, _ y: Int) -> String {
    (0..<bmpW).map { x in
        buf[(y * bmpW + x) * 4 + 3] > 127 ? "#" : "."
    }.joined()
}

/// A black 8×8 body under a mask whose artwork is a white 4×8 bar covering
/// only the body's LEFT half — the shape that separates a working composite
/// from an inert one.
private func halfCoveredBody(clip: Bool, invert: Bool) -> Element {
    .rect(Rect(
        x: 0, y: 0, width: 8, height: 8,
        fill: Fill(color: Color(r: 0, g: 0, b: 0)),
        mask: Mask(
            subtreeElement: .rect(Rect(x: 0, y: 0, width: 4, height: 8,
                                       fill: Fill(color: Color(r: 1, g: 1, b: 1)))),
            clip: clip, invert: invert, disabled: false,
            linked: true, unlinkTransform: nil
        )
    ))
}

/// `clip: true, invert: false` → ``MaskPlan/clipIn``: `α_S ← α_S · M`.
/// Artwork covering only the left half must therefore erase the right half.
/// If the arm is inert the whole body survives.
@Test func aClipInMaskErasesWhereTheArtworkIsAbsent() {
    let (ctx, buf) = makeBitmap()
    defer { buf.deallocate() }
    drawElement(ctx, halfCoveredBody(clip: true, invert: false))
    #expect(rowPattern(buf, 4) == "####............",
            "clipIn must keep only where the artwork is (Rust twin: a_luminance_mask_erases_where_the_artwork_is_absent)")
}

/// `clip: true, invert: true` → ``MaskPlan/clipOut``: `α_S ← α_S · (1 − M)`.
/// The artwork must ERASE the half it covers. If the arm is inert the whole
/// body survives — on an opaque body, indistinguishable from no mask.
@Test func anInvertedMaskErasesWhereTheArtworkIs() {
    let (ctx, buf) = makeBitmap()
    defer { buf.deallocate() }
    drawElement(ctx, halfCoveredBody(clip: true, invert: true))
    #expect(rowPattern(buf, 4) == "....####........",
            "clipOut must erase where the artwork is (Rust twin: an_inverted_mask_erases_where_the_artwork_is)")
}

/// `clip: false, invert: true` collapses to ``MaskPlan/clipOut`` for
/// alpha-based masks (``maskPlan``'s own comment), so the ALPHA-mask spelling
/// of an inverted mask must render byte-identically to the clip spelling.
/// The plan-selection test pins the routing; this pins that the routing
/// reaches a composite that actually runs.
@Test func anAlphaInvertedMaskAgreesWithTheClipSpelling() {
    let (ctxA, bufA) = makeBitmap()
    defer { bufA.deallocate() }
    drawElement(ctxA, halfCoveredBody(clip: false, invert: true))
    #expect(rowPattern(bufA, 4) == "....####........",
            "clip:false/invert:true is the same law through the same arm")
}

/// Row 607 PR B: Mac mask weighting matches ratified A6 (`painter/mod.rs:116-118`):
/// `clipIn` promotes to BT.601 luminance (`A · luma`), while `clipOut` and
/// `revealOutsideBbox` use raw alpha, for both screen and printed PDF.
@Test func macLuminanceWeightingMatchesRatifiedA6ScreenAndPdf() throws {
    func alphaAt(_ elem: Element, x: Int, y: Int) -> Int {
        let (ctx, buf) = makeBitmap()
        defer { buf.deallocate() }
        drawElement(ctx, elem)
        return Int(buf[(y * bmpW + x) * 4 + 3])
    }

    func maskedBody(clip: Bool, invert: Bool, maskColor: Color, maskOpacity: Double = 1.0) -> Element {
        .rect(Rect(
            x: 0, y: 0, width: 8, height: 8,
            fill: Fill(color: Color(r: 0, g: 0, b: 0)),
            mask: Mask(
                subtreeElement: .rect(Rect(x: 0, y: 0, width: 4, height: 8,
                                           fill: Fill(color: maskColor, opacity: maskOpacity))),
                clip: clip, invert: invert, disabled: false,
                linked: true, unlinkTransform: nil
            )
        ))
    }

    // 1. clipIn (LuminanceClipIn): black -> 0, mid-grey -> ~128, pure red -> ~76 (0.299 * 255)
    let aBlackIn = alphaAt(maskedBody(clip: true, invert: false, maskColor: Color(r: 0, g: 0, b: 0)), x: 2, y: 4)
    let aGreyIn  = alphaAt(maskedBody(clip: true, invert: false, maskColor: Color(r: 128.0 / 255.0, g: 128.0 / 255.0, b: 128.0 / 255.0)), x: 2, y: 4)
    let aRedIn   = alphaAt(maskedBody(clip: true, invert: false, maskColor: Color(r: 1, g: 0, b: 0)), x: 2, y: 4)
    #expect(aBlackIn <= 2, "clipIn black mask must hide artwork, got alpha=\(aBlackIn)")
    #expect(abs(aGreyIn - 128) <= 4, "clipIn grey mask must leave ~128 alpha, got \(aGreyIn)")
    #expect(abs(aRedIn - 76) <= 4, "clipIn red mask must use BT.601 (~76), got \(aRedIn)")

    // 2. clipOut (AlphaClipOut, raw alpha): opaque dark/grey/red all erase to 0; 50% opacity leaves ~128
    let aBlackOut = alphaAt(maskedBody(clip: true, invert: true, maskColor: Color(r: 0, g: 0, b: 0)), x: 2, y: 4)
    let aGreyOut  = alphaAt(maskedBody(clip: true, invert: true, maskColor: Color(r: 64.0 / 255.0, g: 64.0 / 255.0, b: 64.0 / 255.0)), x: 2, y: 4)
    let aHalfOut  = alphaAt(maskedBody(clip: true, invert: true, maskColor: Color(r: 0, g: 0, b: 0), maskOpacity: 0.5), x: 2, y: 4)
    #expect(aBlackOut <= 2, "clipOut opaque black mask uses raw alpha (must erase), got alpha=\(aBlackOut)")
    #expect(aGreyOut <= 2, "clipOut opaque dark-grey mask uses raw alpha (must erase), got alpha=\(aGreyOut)")
    #expect(abs(aHalfOut - 128) <= 4, "clipOut 50%-alpha mask must leave ~128 alpha, got \(aHalfOut)")

    // 3. revealOutsideBbox (AlphaRevealOutsideBbox, raw alpha inside bbox): opaque dark/grey reveal fully (255); 50% opacity leaves ~128
    let revBlack = maskedBody(clip: false, invert: false, maskColor: Color(r: 0, g: 0, b: 0))
    let revGrey  = maskedBody(clip: false, invert: false, maskColor: Color(r: 64.0 / 255.0, g: 64.0 / 255.0, b: 64.0 / 255.0))
    let revHalf  = maskedBody(clip: false, invert: false, maskColor: Color(r: 0, g: 0, b: 0), maskOpacity: 0.5)
    #expect(alphaAt(revBlack, x: 2, y: 4) >= 253, "revealOutsideBbox opaque black mask uses raw alpha (must reveal inside bbox)")
    #expect(alphaAt(revGrey, x: 2, y: 4) >= 253, "revealOutsideBbox opaque dark-grey mask uses raw alpha (must reveal inside bbox)")
    #expect(abs(alphaAt(revHalf, x: 2, y: 4) - 128) <= 4, "revealOutsideBbox 50%-alpha mask must leave ~128 inside bbox")
    #expect(alphaAt(revGrey, x: 6, y: 4) >= 253, "revealOutsideBbox must reveal outside bbox")

    // 4. Printed PDF agrees with screen on clipIn luminance and clipOut raw alpha.
    func pdfMinChannel(_ doc: Document) throws -> UInt8 {
        let pdfData = documentToPdf(doc)
        let prov = try #require(CGDataProvider(data: pdfData as CFData))
        let page = try #require(CGPDFDocument(prov)?.page(at: 1))
        let n = 100
        let srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                        space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        cg.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
        cg.fill(CGRect(x: 0, y: 0, width: n, height: n))
        cg.translateBy(x: 0, y: CGFloat(n) - page.getBoxRect(.mediaBox).height)
        cg.drawPDFPage(page)
        let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
        // Sample the interior of the 10..70 square (away from Quartz's 1/3-px PDF
        // soft-mask edge blur).
        var lo: UInt8 = 255
        for y in 20..<60 {
            for x in 20..<60 {
                let i = (y * n + x) * 4
                lo = min(lo, px[i], px[i + 1], px[i + 2])
            }
        }
        return lo
    }
    let pdfBlackDoc = Document(layers: [Layer(children: [
        .rect(Rect(x: 10, y: 10, width: 60, height: 60, fill: Fill(color: Color(r: 0, g: 0, b: 0)),
                   mask: Mask(subtreeElement: .rect(Rect(x: 10, y: 10, width: 60, height: 60,
                                                         fill: Fill(color: Color(r: 0, g: 0, b: 0)))),
                              clip: true, invert: false)))
    ])])
    let pdfGreyDoc = Document(layers: [Layer(children: [
        .rect(Rect(x: 10, y: 10, width: 60, height: 60, fill: Fill(color: Color(r: 0, g: 0, b: 0)),
                   mask: Mask(subtreeElement: .rect(Rect(x: 10, y: 10, width: 60, height: 60,
                                                         fill: Fill(color: Color(r: 128.0 / 255.0, g: 128.0 / 255.0, b: 128.0 / 255.0)))),
                              clip: true, invert: false)))
    ])])
    let pdfInvDarkGreyDoc = Document(layers: [Layer(children: [
        .rect(Rect(x: 10, y: 10, width: 60, height: 60, fill: Fill(color: Color(r: 0, g: 0, b: 0)),
                   mask: Mask(subtreeElement: .rect(Rect(x: 10, y: 10, width: 60, height: 60,
                                                         fill: Fill(color: Color(r: 64.0 / 255.0, g: 64.0 / 255.0, b: 64.0 / 255.0)))),
                              clip: true, invert: true)))
    ])])
    let minBlack = try pdfMinChannel(pdfBlackDoc)
    let minGrey = try pdfMinChannel(pdfGreyDoc)
    let minInvDarkGrey = try pdfMinChannel(pdfInvDarkGreyDoc)
    #expect(minBlack >= 250, "PDF black clipIn mask must leave white page, got minChannel=\(minBlack)")
    #expect(abs(Int(minGrey) - 127) <= 15, "PDF grey clipIn mask must leave ~127 over white (raw alpha would give 0), got minChannel=\(minGrey)")
    #expect(minInvDarkGrey >= 250, "PDF inverted dark-grey clipOut mask uses raw alpha (must erase to white page), got minChannel=\(minInvDarkGrey)")
}

/// Row 586: 100 masked shapes on a 2400×1600 canvas must take bounded layers
/// (not 100 full-page layers) across all three mask plans, and produce exact
/// masked pixels under pan/zoom and for extended `paintedBox` kinds.
@Test func hundredMaskedShapesStayBounded() throws {
    let w = 2400, h = 1600
    let srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    let ctx = try #require(CGContext(
        data: nil, width: w, height: h,
        bitsPerComponent: 8, bytesPerRow: w * 4,
        space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ))
    func makeShapes(clip: Bool, invert: Bool) -> [Element] {
        (0..<100).map { i in
            let x = Double((i * 197) % (w - 80))
            let y = Double((i * 131) % (h - 80))
            let art = Element.rect(Rect(x: x, y: y, width: 30, height: 60, fill: Fill(color: .white)))
            return .rect(Rect(x: x, y: y, width: 60, height: 60,
                              fill: Fill(color: Color(r: 0.2, g: 0.5, b: 0.9)),
                              stroke: Stroke(color: .black, width: 2),
                              mask: Mask(subtreeElement: art, clip: clip, invert: invert)))
        }
    }
    func timeDraw(_ shapes: [Element]) -> Double {
        ctx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        ctx.flush()
        let t0 = DispatchTime.now().uptimeNanoseconds
        for s in shapes { drawElement(ctx, s) }
        ctx.flush()
        _ = ctx.data!.load(as: UInt8.self)
        return Double(DispatchTime.now().uptimeNanoseconds - t0) / 1e6
    }
    for (name, clip, invert) in [("clipIn", true, false), ("clipOut", true, true), ("revealOutsideBbox", false, false)] {
        let shapes = makeShapes(clip: clip, invert: invert)
        let ms = timeDraw(shapes)
        print("ROW586-BENCH mac 2400x1600 100 \(name): \(String(format: "%.1f", ms)) ms")
        #expect(ms < 2000.0, "100 masked shapes (\(name)) took \(String(format: "%.1f", ms)) ms (page-size layer regression)")
    }
}

/// Row 586: bounded mask layers land cleanly under pan/zoom across all three
/// plans, skip off-canvas masked shapes cleanly, and clip zero pixels for
/// brushes, overflowing area text, text on a path, and compound shapes.
@Test func aMaskedShapeIsDrawnWhereTheViewPutsItAndClipsNothing() throws {
    let srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    func renderPixels(_ w: Int, _ h: Int, _ draw: (CGContext) -> Void) throws -> [UInt8] {
        var bytes = [UInt8](repeating: 0, count: w * h * 4)
        let ctx = try bytes.withUnsafeMutableBytes { raw -> CGContext in
            try #require(CGContext(
                data: raw.baseAddress, width: w, height: h,
                bitsPerComponent: 8, bytesPerRow: w * 4,
                space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            ))
        }
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: 1, y: -1)
        draw(ctx)
        return bytes
    }

    // 1. Pan + zoom across all three plans.
    for (name, clip, invert, leftA, rightA) in [
        ("clipIn", true, false, 128, 0),
        ("clipOut", true, true, 0, 255),
        ("revealOutsideBbox", false, false, 255, 255),
    ] {
        let px = try renderPixels(100, 100) { ctx in
            ctx.translateBy(x: 50, y: 40)
            ctx.scaleBy(x: 2, y: 2)
            let art = Element.rect(Rect(
                x: 5, y: 5, width: 5, height: 10,
                fill: Fill(color: (clip && !invert) ? Color(r: 0.5, g: 0.5, b: 0.5) : .white)
            ))
            let elem = Element.rect(Rect(
                x: 5, y: 5, width: 10, height: 10,
                fill: Fill(color: .black),
                mask: Mask(subtreeElement: art, clip: clip, invert: invert)
            ))
            drawElement(ctx, elem)
        }
        func a(_ x: Int, _ y: Int) -> Int { Int(px[(y * 100 + x) * 4 + 3]) }
        #expect(abs(a(65, 60) - leftA) <= 4, "\(name) left: \(a(65, 60)), want \(leftA)")
        #expect(abs(a(75, 60) - rightA) <= 4, "\(name) right: \(a(75, 60)), want \(rightA)")
        #expect(a(10, 10) == 0, "\(name) outside must stay clear")
    }

    // 2. Covering white clipIn mask over brush, overflowing area text, text-on-path,
    // and compound shape must match unmasked pixels (zero clipping from paintedBox).
    try withCanvasBrushRegistry {
        let saved = canvasBrushLibrariesSnapshot()
        defer { setCanvasBrushLibraries(saved) }
        setCanvasBrushLibraries([
            "t": ["brushes": [
                ["slug": "cal", "type": "calligraphic", "angle": 30.0, "roundness": 60.0, "size": 16.0],
                ["slug": "bri", "type": "bristle", "size": 8.0, "density": 50.0, "thickness": 30.0, "opacity": 60.0],
            ]]
        ])
        let cover = Element.rect(Rect(x: 0, y: 0, width: 160, height: 160, fill: Fill(color: .white)))
        let whiteMask = Mask(subtreeElement: cover, clip: true, invert: false)
        let calPath = Element.path(Path(
            d: [.moveTo(20, 40), .lineTo(120, 70)], fill: nil,
            stroke: Stroke(color: .black, width: 2), strokeBrush: "t/cal", fillRule: .nonzero
        ))
        let briPath = Element.path(Path(
            d: [.moveTo(20, 50), .lineTo(80, 90), .lineTo(130, 40)], fill: nil,
            stroke: Stroke(color: .black, width: 2), strokeBrush: "t/bri", fillRule: .nonzero
        ))
        let area = Element.text(Text(
            x: 15, y: 20, tspans: [Tspan(content: "alpha beta gamma delta epsilon zeta")],
            fontSize: 14, width: 45, height: 12, fill: Fill(color: .black)
        ))
        let tp = Element.textPath(TextPath(
            d: [.moveTo(20, 80), .lineTo(140, 80)], tspans: [Tspan(content: "hello")],
            fontSize: 14, fill: Fill(color: .black)
        ))
        let compound = Element.live(.compoundShape(CompoundShape(
            operation: .union,
            operands: [
                .rect(Rect(x: 20, y: 20, width: 40, height: 40, fill: Fill(color: .black))),
                .rect(Rect(x: 40, y: 40, width: 40, height: 40, fill: Fill(color: .black))),
            ],
            name: nil,
            fill: Fill(color: Color(r: 0.2, g: 0.5, b: 0.9)),
            stroke: Stroke(color: .black, width: 4)
        )))
        for (label, elem) in [("cal", calPath), ("bri", briPath), ("area", area), ("textPath", tp), ("compound", compound)] {
            #expect(paintedBox(elem, NullResolver()) != nil, "\(label): paintedBox must be known")
            let p1 = try renderPixels(160, 160) { ctx in drawElement(ctx, elem) }
            let p2 = try renderPixels(160, 160) { ctx in drawElement(ctx, withMask(elem, mask: whiteMask)) }
            let painted = stride(from: 3, to: p1.count, by: 4).filter { p1[$0] > 0 }.count
            #expect(painted > 20, "\(label): expected painted pixels, got \(painted)")
            let maxDiff = zip(p1, p2).map { abs(Int($0) - Int($1)) }.max() ?? 0
            #expect(maxDiff <= 2, "\(label): masked pixels clipped vs unmasked (maxDiff=\(maxDiff))")
        }
    }
}
