import Testing
import Foundation
@testable import JasLib

// Mirrors path_text_layout tests in jas_dioxus/src/algorithms/path_text_layout.rs.

private func straight() -> [PathCommand] {
    [.moveTo(0, 0), .lineTo(100, 0)]
}

private func fixedMeasure(_ w: Double) -> (String) -> Double {
    { s in Double(s.count) * w }
}

@Test func ptlEmptyContentIsEmptyLayout() {
    let l = layoutPathText(straight(), content: "", startOffset: 0.0, fontSize: 16.0, measure: fixedMeasure(10.0))
    #expect(l.charCount == 0)
    #expect(l.glyphs.isEmpty)
}

@Test func ptlGlyphsAdvanceAlongStraightPath() {
    let l = layoutPathText(straight(), content: "abc", startOffset: 0.0, fontSize: 16.0, measure: fixedMeasure(10.0))
    #expect(l.glyphs.count == 3)
    #expect(abs(l.glyphs[0].cx - 5.0) < 1e-6)
    #expect(abs(l.glyphs[1].cx - 15.0) < 1e-6)
    #expect(abs(l.glyphs[2].cx - 25.0) < 1e-6)
    for g in l.glyphs {
        #expect(abs(g.cy) < 1e-6)
        #expect(abs(g.angle) < 1e-6)
    }
}

@Test func ptlCursorPosAtStartIsPathOrigin() {
    let l = layoutPathText(straight(), content: "abc", startOffset: 0.0, fontSize: 16.0, measure: fixedMeasure(10.0))
    let p = l.cursorPos(0)!
    #expect(abs(p.0) < 1e-6)
    #expect(abs(p.1) < 1e-6)
}

/// Row 112 (flask §895): an EMPTY session draws its caret at the path point
/// of `startOffset`, along the tangent, before the first character.
@Test func ptlCursorPosOnAnEmptyLayoutIsTheStartPointAlongTheTangent() {
    let m = fixedMeasure(10.0)
    let l = layoutPathText(straight(), content: "", startOffset: 0.25, fontSize: 16.0, measure: m)
    let p = l.cursorPos(0)
    #expect(p != nil, "an empty session still has a caret")
    if let (x, y, a) = p {
        #expect(abs(x - 25.0) < 1e-6 && abs(y) < 1e-6 && abs(a) < 1e-6, "(\(x), \(y), \(a))")
    }
    let vertical: [PathCommand] = [.moveTo(0, 0), .lineTo(0, 100)]
    let v = layoutPathText(vertical, content: "", startOffset: 0.5, fontSize: 16.0, measure: m)
    let q = v.cursorPos(0)
    #expect(q != nil, "a caret on the vertical path")
    if let (x, y, a) = q {
        #expect(abs(x) < 1e-6 && abs(y - 50.0) < 1e-6 && abs(a - Double.pi / 2) < 1e-6, "(\(x), \(y), \(a))")
    }
    // A degenerate path still has no caret.
    let d = layoutPathText([.moveTo(5, 5)], content: "", startOffset: 0.0, fontSize: 16.0, measure: m)
    #expect(d.cursorPos(0) == nil)
}

@Test func ptlCursorPosAtEndIsAfterLastGlyph() {
    let l = layoutPathText(straight(), content: "abc", startOffset: 0.0, fontSize: 16.0, measure: fixedMeasure(10.0))
    let p = l.cursorPos(3)!
    #expect(abs(p.0 - 30.0) < 1e-6)
}

@Test func ptlHitTestPicksNearestCursorIndex() {
    let l = layoutPathText(straight(), content: "abc", startOffset: 0.0, fontSize: 16.0, measure: fixedMeasure(10.0))
    #expect(l.hitTest(12.0, 0.0) == 1)
    #expect(l.hitTest(1000.0, 0.0) == 3)
    #expect(l.hitTest(-100.0, 0.0) == 0)
}

/// Row 770: an anchored line may begin before its path. Letters off either end
/// are not drawn, so a click never lands on one. Mirrors Rust's
/// `letters_off_the_path_are_hidden_and_take_no_click`.
@Test func ptlLettersOffThePathAreHiddenAndTakeNoClick() throws {
    func at(_ text: String, _ start: Double) -> PathTextLayout {
        layoutPathText(straight(), content: text, startOffset: start, fontSize: 16.0, measure: fixedMeasure(10.0))
    }
    let before = at("abcd", -0.2)
    #expect(before.glyphs.map(\.overflow) == [true, true, false, false])
    #expect(abs(before.glyphs[2].cx - 5.0) < 1e-6 && abs(before.glyphs[3].cx - 15.0) < 1e-6)
    #expect([-50.0, 1.0, 9.0, 50.0].map { before.hitTest($0, 0.0) } == [2, 2, 3, 4])
    // Twelve letters on a path of ten.
    #expect([94.0, 96.0, 1000.0].map { at("abcdefghijkl", 0.0).hitTest($0, 0.0) } == [9, 10, 10])
    // None is shown.
    #expect([-50.0, 50.0].map { at("abcd", -1.0).hitTest($0, 0.0) } == [0, 0])
    // Row 788: the caret after the last letter stands past its spacing, and a click
    // goes by the half of the letter and its spacing, as on a line.
    let spaced = layoutPathText(straight(), content: "ab", startOffset: 0.1, fontSize: 16.0, spacing: 6.0, measure: fixedMeasure(10.0))
    #expect([0, 1, 2].map { spaced.cursorPos($0)!.0.rounded() } == [10, 26, 42])
    #expect([14.0, 17.0, 19.0, 25.0, 33.0, 35.0, 41.0].map { spaced.hitTest($0, 0.0) } == [0, 0, 1, 1, 1, 2, 2])
    // An empty line's caret stands where the path begins.
    let caret = try #require(at("", -0.5).cursorPos(0))
    #expect(caret == (0.0, 0.0, 0.0))
}

@Test func ptlStartOffsetShiftsGlyphsAlongPath() {
    let l = layoutPathText(straight(), content: "abc", startOffset: 0.5, fontSize: 16.0, measure: fixedMeasure(10.0))
    #expect(abs(l.glyphs[0].cx - 55.0) < 1e-6)
    #expect(abs(l.glyphs[1].cx - 65.0) < 1e-6)
    #expect(abs(l.glyphs[2].cx - 75.0) < 1e-6)
}

@Test func ptlTotalLengthMatchesStraightPath() {
    let l = layoutPathText(straight(), content: "ab", startOffset: 0.0, fontSize: 16.0, measure: fixedMeasure(10.0))
    #expect(abs(l.totalLength - 100.0) < 1e-6)
}

@Test func ptlCursorPosForIndexInMiddle() {
    let l = layoutPathText(straight(), content: "abc", startOffset: 0.0, fontSize: 16.0, measure: fixedMeasure(10.0))
    let p = l.cursorPos(1)!
    #expect(abs(p.0 - 10.0) < 1e-6)
}

@Test func ptlEmptyPathHasZeroTotalLength() {
    let l = layoutPathText([], content: "abc", startOffset: 0.0, fontSize: 16.0, measure: fixedMeasure(10.0))
    #expect(l.totalLength == 0.0)
}

@Test func ptlGlyphsOverflowWhenPathTooShort() {
    let l = layoutPathText(straight(), content: "abcdefghijkl", startOffset: 0.0, fontSize: 16.0, measure: fixedMeasure(10.0))
    #expect(l.glyphs.contains(where: { $0.overflow }))
}
