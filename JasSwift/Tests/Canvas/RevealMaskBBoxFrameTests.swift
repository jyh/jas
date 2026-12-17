import CoreGraphics
import Foundation
import Testing
@testable import JasLib

/// ⚖️ THE REVEAL-BBOX FRAME CONTRACT, ruled 2026-08-31 (A6 §3.3): the reveal
/// law's bounding box is the axis-aligned bounds OF the transformed mask
/// subtree — `bounds(mask_xf · subtree)`, never the transformed rect as a
/// region — computed in the frame where the clip is applied.
///
/// This is the Swift twin of jas_dioxus's
/// `ph4_conversion_tests::a_rotated_reveal_mask_clips_the_box_of_what_it_draws`,
/// on the same input and pinned to the same row pattern, because the prime
/// directive is exact functional equivalence across the active ports: body
/// black 16×8; artwork white rect (4,0,8,8), UNLINKED mask carrying a 45°
/// rotation about (8,4) → the diamond `|x−8| + |y−4| ≤ 4√2`, bbox
/// x ∈ [2.34, 13.66]. Rows 1 and 6 (the input is symmetric about y = 4, so
/// the assertion is orientation-proof): kept outside the bbox (px 0–1,
/// 14–15), erased inside it where the diamond is absent (px 2–4, 11–13),
/// kept on the diamond (px 5–10).
///
/// The pre-ruling renderer set the clip AFTER the mask transform went on the
/// context, so it clipped the ROTATED rect — for rect artwork filling its own
/// bounds, clip region == artwork support and the mask was a NO-OP: this row
/// rendered all-'#'.
///
/// A pixel test because the clip region is CGContext state, observable only
/// through what survives the composite.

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

/// The discriminating document: a full-canvas body under an unlinked reveal
/// mask whose captured transform is a 45° rotation about (8,4).
private func rotatedRevealDoc() -> Element {
    let s = 0.5.squareRoot()
    let rot = Transform(a: s, b: s, c: -s, d: s, e: 8.0 - 4.0 * s, f: 4.0 - 12.0 * s)
    return .rect(Rect(
        x: 0, y: 0, width: 16, height: 8,
        fill: Fill(color: Color(r: 0, g: 0, b: 0)),
        mask: Mask(
            subtreeElement: .rect(Rect(x: 4, y: 0, width: 8, height: 8,
                                       fill: Fill(color: Color(r: 1, g: 1, b: 1)))),
            clip: false, invert: false, disabled: false,
            linked: false, unlinkTransform: rot
        )
    ))
}

/// The isolation half on an axis-aligned input — the twin of jas_dioxus's
/// `reveal_outside_bbox_punches_the_gap_in_its_artwork`: bbox 0..8, artwork
/// bars 0..2 and 6..8, so the 2..6 gap must be masked away. Before the
/// repair the `.destinationIn` was clobbered by `drawElementBody`'s own
/// blend-mode set and the bars painted OVER the body instead of masking it:
/// this row rendered `########` where the law says `##....##`.
@Test func revealOutsideBboxPunchesTheGapInItsArtwork() {
    let (ctx, buf) = makeBitmap()
    defer { buf.deallocate() }
    let bars: Element = .group(Group(children: [
        .rect(Rect(x: 0, y: 0, width: 2, height: 8,
                   fill: Fill(color: Color(r: 1, g: 1, b: 1)))),
        .rect(Rect(x: 6, y: 0, width: 2, height: 8,
                   fill: Fill(color: Color(r: 1, g: 1, b: 1)))),
    ]))
    let doc: Element = .rect(Rect(
        x: 0, y: 0, width: 8, height: 8,
        fill: Fill(color: Color(r: 0, g: 0, b: 0)),
        mask: Mask(subtreeElement: bars, clip: false, invert: false)
    ))
    drawElement(ctx, doc)
    #expect(rowPattern(buf, 4) == "##....##........",
            "inside the bbox only the artwork survives; outside it nothing was drawn")
}

@Test func aRotatedRevealMaskClipsTheBoxOfWhatItDraws() {
    let (ctx, buf) = makeBitmap()
    defer { buf.deallocate() }
    drawElement(ctx, rotatedRevealDoc())
    let want = "##...######...##"
    #expect(rowPattern(buf, 1) == want,
            "the ruled A6 §3.3 contract: clip the BOX of the transformed mask subtree, not the rotated rect (which makes the reveal law a no-op)")
    #expect(rowPattern(buf, 6) == want,
            "…and the mirror row agrees (the input is symmetric about y = 4)")
}

/// The same contract with the transform on the SUBTREE itself (row 521), the
/// twin of jas_dioxus's
/// `a_reveal_mask_boxes_its_subtree_through_the_subtrees_own_transform`: the
/// mask root is a group wearing a +4 translate around a white 8×8 rect, so the
/// artwork is painted at x 4–12 and the reveal box is (4, 0, 8, 8). The 16-wide
/// body is kept everywhere: outside the box, and inside it under the white
/// artwork. Before the fix the box was the root's STORED (0, 0, 8, 8), and
/// x 0–4, where no mask is drawn, was erased: `....############`.
@Test func aRevealMaskBoxesItsSubtreeThroughTheSubtreesOwnTransform() {
    let (ctx, buf) = makeBitmap()
    defer { buf.deallocate() }
    let artwork: Element = .group(Group(children: [
        .rect(Rect(x: 0, y: 0, width: 8, height: 8,
                   fill: Fill(color: Color(r: 1, g: 1, b: 1)))),
    ], transform: Transform(a: 1, b: 0, c: 0, d: 1, e: 4, f: 0)))
    let doc: Element = .rect(Rect(
        x: 0, y: 0, width: 16, height: 8,
        fill: Fill(color: Color(r: 0, g: 0, b: 0)),
        mask: Mask(subtreeElement: artwork, clip: false, invert: false)
    ))
    drawElement(ctx, doc)
    #expect(rowPattern(buf, 4) == "################",
            "the reveal box is where the subtree is painted")
}

/// The composite's ORDER, the twin of jas_dioxus's
/// `a6_reveal_law_turns_the_subtree_before_the_masks_transform`: the subtree's
/// own quarter turn `matrix(0, 1, -1, 0, 40, 20)` first, then the mask's
/// translate (5, 7): stored (0, 0, 20, 10) -> (35, 27, 10, 20). The other order
/// would give (23, 25, 10, 20).
@Test func maskRevealBoxTurnsTheSubtreeBeforeTheMasksTransform() {
    let turn = Transform(a: 0, b: 1, c: -1, d: 0, e: 40, f: 20)
    let shift = Transform(a: 1, b: 0, c: 0, d: 1, e: 5, f: 7)
    let b = maskRevealBox((0, 0, 20, 10), own: turn, maskXf: shift)
    #expect([b.0, b.1, b.2, b.3] == [35, 27, 10, 20])
}
