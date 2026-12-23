import Testing
@testable import JasLib

// Mirrors the layout tests in `text_layout_test.py` and the layout
// tests in `jas_dioxus/src/geometry/text_layout.rs`. Uses the
// deterministic stub measurer (10 pixels per char at fontSize=10) so
// geometric assertions are exact.

private func fixedMeasure(_ width: Double) -> (String) -> Double {
    { s in Double(s.count) * width }
}

@Test func emptyContentProducesOneLine() {
    let lay = layoutText("", maxWidth: 100, fontSize: 10, measure: fixedMeasure(10))
    #expect(lay.lines.count == 1)
    #expect(lay.glyphs.isEmpty)
    #expect(lay.charCount == 0)
}

@Test func singleLineNoWrap() {
    let lay = layoutText("hello", maxWidth: 1000, fontSize: 10, measure: fixedMeasure(10))
    #expect(lay.lines.count == 1)
    #expect(lay.glyphs.count == 5)
    #expect(lay.glyphs[0].x == 0)
    #expect(lay.glyphs[1].x == 10)
}

@Test func hardBreakNewline() {
    let lay = layoutText("a\nb", maxWidth: 1000, fontSize: 10, measure: fixedMeasure(10))
    #expect(lay.lines.count == 2)
    #expect(lay.lines[0].hardBreak == true)
}

@Test func newlineWithMaxWidthZero() {
    // Point text uses maxWidth=0; verify hard breaks still produce
    // multi-line layout (this is what the type tool relies on for the
    // editing-overlay bbox to grow vertically).
    let lay = layoutText("ab\ncd", maxWidth: 0, fontSize: 16, measure: fixedMeasure(8))
    #expect(lay.lines.count == 2)
    #expect(lay.lines[0].end == 2)
    #expect(lay.lines[1].start == 3)
}

@Test func softWrapAtWordBoundary() {
    // "hello world" — at width 60 should wrap before "world".
    let lay = layoutText("hello world", maxWidth: 60, fontSize: 10, measure: fixedMeasure(10))
    #expect(lay.lines.count == 2)
}

@Test func cursorXYAtStartIsZero() {
    let lay = layoutText("abc", maxWidth: 1000, fontSize: 10, measure: fixedMeasure(10))
    let (x, _, _) = lay.cursorXY(0)
    #expect(x == 0)
}

@Test func cursorXYAtEndIsRightOfLastGlyph() {
    let lay = layoutText("abc", maxWidth: 1000, fontSize: 10, measure: fixedMeasure(10))
    let (x, _, _) = lay.cursorXY(3)
    #expect(x == 30)
}

@Test func hitTestMapsXToCharIndex() {
    let lay = layoutText("abc", maxWidth: 1000, fontSize: 10, measure: fixedMeasure(10))
    #expect(lay.hitTest(-5, 5) == 0)
    #expect(lay.hitTest(4, 5) == 0)
    #expect(lay.hitTest(7, 5) == 1)
    #expect(lay.hitTest(100, 5) >= 3)
}

@Test func cursorUpFromSecondLineMovesTowardStart() {
    let lay = layoutText("hello world", maxWidth: 60, fontSize: 10, measure: fixedMeasure(10))
    // From end-of-content (on line 1) cursorUp must move strictly back.
    let endCursor = lay.charCount
    let upCursor = lay.cursorUp(endCursor)
    #expect(upCursor < endCursor)
}

@Test func orderedRangeSwapsArguments() {
    let (a, b) = orderedRange(5, 2)
    #expect(a == 2 && b == 5)
}

// MARK: - Phase 5 paragraph-aware layout

@Test func emptyParagraphListMatchesPlainLayout() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let plain = layoutText("hello world", maxWidth: 100, fontSize: 16, measure: m)
    let para = layoutTextWithParagraphs("hello world", maxWidth: 100,
                                         fontSize: 16, paragraphs: [], measure: m)
    #expect(plain.lines.count == para.lines.count)
    #expect(plain.glyphs.count == para.glyphs.count)
    for (a, b) in zip(plain.glyphs, para.glyphs) {
        #expect(a.x == b.x)
        #expect(a.right == b.right)
        #expect(a.line == b.line)
    }
}

@Test func leftIndentShiftsEveryLine() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    // "hello world" at width 60 with leftIndent 20 → effective 40 → wraps.
    let segs = [ParagraphSegment(charStart: 0, charEnd: 11, leftIndent: 20)]
    let l = layoutTextWithParagraphs("hello world", maxWidth: 60,
                                      fontSize: 16, paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 20)
}

@Test func rightIndentNarrowsWrapWidth() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 11, rightIndent: 60)]
    let l = layoutTextWithParagraphs("hello world", maxWidth: 110,
                                      fontSize: 16, paragraphs: segs, measure: m)
    #expect(l.lines.count >= 2)
}

@Test func firstLineIndentOnlyShiftsFirstLine() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 11,
                                  firstLineIndent: 25)]
    let l = layoutTextWithParagraphs("hello world", maxWidth: 60,
                                      fontSize: 16, paragraphs: segs, measure: m)
    let firstLineFirst = l.glyphs.first(where: { $0.line == 0 })!
    let secondLineFirst = l.glyphs.first(where: { $0.line == 1 })!
    #expect(firstLineFirst.x == 25)
    #expect(secondLineFirst.x == 0)
}

@Test func alignmentCenterShiftsToCenter() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    // "hi" (20 wide) centered in 100 → x = (100-20)/2 = 40.
    let segs = [ParagraphSegment(charStart: 0, charEnd: 2, textAlign: .center)]
    let l = layoutTextWithParagraphs("hi", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 40)
}

@Test func alignmentRightShiftsToRightEdge() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 2, textAlign: .right)]
    let l = layoutTextWithParagraphs("hi", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 80)
}

@Test func spaceBeforeSkippedForFirstParagraph() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [
        ParagraphSegment(charStart: 0, charEnd: 2, spaceBefore: 50, spaceAfter: 0),
        ParagraphSegment(charStart: 2, charEnd: 4, spaceBefore: 30),
    ]
    let l = layoutTextWithParagraphs("abcd", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.lines.count == 2)
    #expect(l.lines[0].top == 0)        // first para: no space_before
    #expect(l.lines[1].top == 46)       // 16 (line) + 30 (space_before)
}

@Test func spaceAfterInsertsGap() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [
        ParagraphSegment(charStart: 0, charEnd: 2, spaceAfter: 20),
        ParagraphSegment(charStart: 2, charEnd: 4),
    ]
    let l = layoutTextWithParagraphs("abcd", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.lines[1].top == 36)       // 16 + 20
}

@Test func alignmentWithIndentUsesRemainingWidth() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    // "hi" centered in box of effective width 80 (100-20 left).
    // (80-20)/2 = 30; +20 leftIndent → x=50.
    let segs = [ParagraphSegment(charStart: 0, charEnd: 2,
                                  leftIndent: 20, textAlign: .center)]
    let l = layoutTextWithParagraphs("hi", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 50)
}

// MARK: - buildParagraphSegments

@Test func buildSegmentsNoWrapperYieldsEmpty() {
    let segs = buildParagraphSegments(
        tspans: [Tspan(id: 0, content: "hello")],
        content: "hello", isArea: true)
    #expect(segs.isEmpty)
}

@Test func buildSegmentsSingleWrapperCoversContent() {
    let segs = buildParagraphSegments(
        tspans: [
            Tspan(id: 0, content: "", jasRole: "paragraph", jasLeftIndent: 12),
            Tspan(id: 1, content: "hello"),
        ],
        content: "hello", isArea: true)
    #expect(segs.count == 1)
    #expect(segs[0].charStart == 0)
    #expect(segs[0].charEnd == 5)
    #expect(segs[0].leftIndent == 12)
}

@Test func buildSegmentsTwoWrappersSplitContent() {
    let segs = buildParagraphSegments(
        tspans: [
            Tspan(id: 0, content: "", jasRole: "paragraph"),
            Tspan(id: 1, content: "ab"),
            Tspan(id: 2, content: "", jasRole: "paragraph",
                  textAlign: "center", jasSpaceBefore: 6),
            Tspan(id: 3, content: "cde"),
        ],
        content: "abcde", isArea: true)
    #expect(segs.count == 2)
    #expect(segs[0].charEnd == 2)
    #expect(segs[1].charStart == 2)
    #expect(segs[1].charEnd == 5)
    #expect(segs[1].spaceBefore == 6)
    #expect(segs[1].textAlign == TextAlign.center)
}

// MARK: - Phase 6 list markers

@Test func markerTextBullets() {
    #expect(markerText("bullet-disc", counter: 1) == "\u{2022}")
    #expect(markerText("bullet-open-circle", counter: 99) == "\u{25CB}")
    #expect(markerText("bullet-square", counter: 1) == "\u{25A0}")
    #expect(markerText("bullet-open-square", counter: 1) == "\u{25A1}")
    #expect(markerText("bullet-dash", counter: 1) == "\u{2013}")
    #expect(markerText("bullet-check", counter: 1) == "\u{2713}")
}

@Test func markerTextDecimal() {
    #expect(markerText("num-decimal", counter: 1) == "1.")
    #expect(markerText("num-decimal", counter: 42) == "42.")
}

@Test func markerTextAlpha() {
    #expect(markerText("num-lower-alpha", counter: 1) == "a.")
    #expect(markerText("num-lower-alpha", counter: 26) == "z.")
    #expect(markerText("num-lower-alpha", counter: 27) == "aa.")
    #expect(markerText("num-upper-alpha", counter: 28) == "AB.")
}

@Test func markerTextRoman() {
    #expect(markerText("num-lower-roman", counter: 1) == "i.")
    #expect(markerText("num-lower-roman", counter: 4) == "iv.")
    #expect(markerText("num-lower-roman", counter: 9) == "ix.")
    #expect(markerText("num-upper-roman", counter: 1990) == "MCMXC.")
}

@Test func markerTextUnknownStyleReturnsEmpty() {
    #expect(markerText("invented-style", counter: 1) == "")
}

@Test func computeCountersConsecutiveDecimalRun() {
    let segs = (0..<3).map { _ in
        ParagraphSegment(charStart: 0, charEnd: 0, listStyle: "num-decimal")
    }
    #expect(computeCounters(segs) == [1, 2, 3])
}

@Test func computeCountersBulletBreaksRun() {
    let segs = [
        ParagraphSegment(listStyle: "num-decimal"),
        ParagraphSegment(listStyle: "num-decimal"),
        ParagraphSegment(listStyle: "bullet-disc"),
        ParagraphSegment(listStyle: "num-decimal"),
    ]
    #expect(computeCounters(segs) == [1, 2, 0, 1])
}

@Test func computeCountersDifferentNumStyleResets() {
    let segs = [
        ParagraphSegment(listStyle: "num-decimal"),
        ParagraphSegment(listStyle: "num-decimal"),
        ParagraphSegment(listStyle: "num-lower-alpha"),
        ParagraphSegment(listStyle: "num-lower-alpha"),
    ]
    #expect(computeCounters(segs) == [1, 2, 1, 2])
}

@Test func computeCountersNoStyleBreaksRun() {
    let segs = [
        ParagraphSegment(listStyle: "num-decimal"),
        ParagraphSegment(listStyle: nil),
        ParagraphSegment(listStyle: "num-decimal"),
    ]
    #expect(computeCounters(segs) == [1, 0, 1])
}

// List-marker paragraph starts (PARAGRAPH.md: a paragraph is a
// wrapper tspan; the run rule counts consecutive paragraphs). A
// marker paragraph starts at each segment's first line AND after
// each hard break inside a segment; a soft wrap starts nothing.
private func markerReadout(_ content: String, _ segs: [ParagraphSegment],
                           maxWidth: Double = 0) -> [String] {
    let l = layoutTextWithParagraphs(content, maxWidth: maxWidth, fontSize: 10,
                                     paragraphs: segs, measure: fixedMeasure(10))
    return listMarkerParagraphs(lines: l.lines, segs: segs).map {
        "\($0.lineIdx):\(markerText($0.style ?? "", counter: $0.counter))"
    }
}

@Test func listMarkerEachWrapperStartsAParagraph() {
    // Two num-decimal wrappers with no "\n" between them: the
    // second wrapper is the second list item.
    let segs = [
        ParagraphSegment(charStart: 0, charEnd: 3, listStyle: "num-decimal"),
        ParagraphSegment(charStart: 3, charEnd: 6, listStyle: "num-decimal"),
    ]
    #expect(markerReadout("OneTwo", segs) == ["0:1.", "1:2."])
}

@Test func listMarkerHardBreakInsideOneWrapperStartsAParagraph() {
    let segs = [ParagraphSegment(charStart: 0, charEnd: 3, listStyle: "num-decimal")]
    #expect(markerReadout("a\nb", segs) == ["0:1.", "1:2."])
}

@Test func listMarkerSoftWrapStartsNothing() {
    // "aa bb" at 30 wide (marker gap 0) wraps into two lines of
    // one paragraph: one marker.
    let segs = [ParagraphSegment(charStart: 0, charEnd: 5, listStyle: "num-decimal",
                                 markerGap: 0)]
    let l = layoutTextWithParagraphs("aa bb", maxWidth: 30, fontSize: 10,
                                     paragraphs: segs, measure: fixedMeasure(10))
    #expect(l.lines.count == 2)
    #expect(markerReadout("aa bb", segs, maxWidth: 30) == ["0:1."])
}

@Test func listMarkerBulletWrapperBreaksTheRun() {
    let segs = [
        ParagraphSegment(charStart: 0, charEnd: 1, listStyle: "num-decimal"),
        ParagraphSegment(charStart: 1, charEnd: 2, listStyle: "bullet-disc"),
        ParagraphSegment(charStart: 2, charEnd: 3, listStyle: "num-decimal"),
    ]
    #expect(markerReadout("abc", segs) == ["0:1.", "1:\u{2022}", "2:1."])
}

@Test func listStylePushesTextByMarkerGap() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 2,
                                  listStyle: "bullet-disc",
                                  markerGap: 12)]
    let l = layoutTextWithParagraphs("hi", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 12)
}

@Test func listStyleCombinesLeftIndentAndMarkerGap() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 2,
                                  leftIndent: 20,
                                  listStyle: "num-decimal",
                                  markerGap: 12)]
    let l = layoutTextWithParagraphs("hi", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 32)
}

@Test func listStyleIgnoresFirstLineIndent() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 2,
                                  firstLineIndent: 25,
                                  listStyle: "bullet-disc",
                                  markerGap: 12)]
    let l = layoutTextWithParagraphs("hi", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 12)  // not 12 + 25
}

@Test func listSegmentCarriesStyleAndMarkerGap() {
    let segs = buildParagraphSegments(
        tspans: [
            Tspan(id: 0, content: "", jasRole: "paragraph",
                  jasListStyle: "bullet-disc"),
            Tspan(id: 1, content: "hello"),
        ],
        content: "hello", isArea: true)
    #expect(segs[0].listStyle == "bullet-disc")
    #expect(segs[0].markerGap == markerGapPt)
}

// MARK: - Phase 7 hanging punctuation

@Test func leftHangerClassMembership() {
    for c: Character in ["\"", "'", "\u{201C}", "\u{2018}",
                          "\u{00AB}", "\u{2039}", "(", "[", "{"] {
        #expect(isLeftHanger(c) == true)
    }
    for c: Character in ["a", ".", ",", ")", "]", "}", "\u{201D}"] {
        #expect(isLeftHanger(c) == false)
    }
}

@Test func rightHangerClassMembership() {
    for c: Character in ["\"", "'", "\u{201D}", "\u{2019}",
                          "\u{00BB}", "\u{203A}", ")", "]", "}",
                          ".", ",", "-", "\u{2013}", "\u{2014}"] {
        #expect(isRightHanger(c) == true)
    }
    for c: Character in ["a", "\u{201C}", "\u{2018}", "(", "[", "{"] {
        #expect(isRightHanger(c) == false)
    }
}

@Test func hangingOffNoEffect() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 4,
                                  textAlign: .left, hangingPunctuation: false)]
    let l = layoutTextWithParagraphs("(ab)", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 0)
}

@Test func leftAlignedLeftHangerShiftsIntoLeftMargin() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 4,
                                  textAlign: .left, hangingPunctuation: true)]
    let l = layoutTextWithParagraphs("(abc", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == -10)  // '(' in margin
    #expect(l.glyphs[1].x == 0)    // 'a' at edge
}

@Test func leftAlignedRightHangerDoesNotShift() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 3,
                                  textAlign: .left, hangingPunctuation: true)]
    let l = layoutTextWithParagraphs("ab.", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 0)
    #expect(l.glyphs[2].x == 20)  // '.' inside the box
}

@Test func rightAlignedRightHangerSticksOutsideRightEdge() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 3,
                                  textAlign: .right, hangingPunctuation: true)]
    let l = layoutTextWithParagraphs("ab.", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[1].right == 100)  // 'b' at the edge
    #expect(l.glyphs[2].x == 100)      // '.' sticks out
}

@Test func rightAlignedLeftHangerDoesNotShift() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 3,
                                  textAlign: .right, hangingPunctuation: true)]
    let l = layoutTextWithParagraphs("(ab", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[2].right == 100)
    #expect(l.glyphs[0].x == 70)  // '(' inside, normal right-align
}

@Test func centeredBothSidesHang() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 4,
                                  textAlign: .center, hangingPunctuation: true)]
    let l = layoutTextWithParagraphs("(ab.", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    // effective_visible_w = 20; shift = (100-20)/2 - 10 = 30.
    #expect(l.glyphs[0].x == 30)
    #expect(l.glyphs[1].x == 40)
    #expect(l.glyphs[2].x == 50)
    #expect(l.glyphs[3].x == 60)
}

@Test func dashHangsAtEolWhenRightAligned() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 3,
                                  textAlign: .right, hangingPunctuation: true)]
    let l = layoutTextWithParagraphs("ab-", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[2].x == 100)  // '-' hangs right
}

@Test func hangingWithLeftIndentOffsetsRelativeToIndent() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 3,
                                  leftIndent: 20, textAlign: .left,
                                  hangingPunctuation: true)]
    let l = layoutTextWithParagraphs("(ab", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.glyphs[0].x == 10)  // '(' = 20 - 10
    #expect(l.glyphs[1].x == 20)  // 'a' at left_indent edge
}

// MARK: - Phase 10: Justify path via Knuth-Plass composer

@Test func justifyRaggedLastLineKeepsNaturalGlue() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 8, textAlign: .justify)]
    let l = layoutTextWithParagraphs("ab cd ef", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    let last = l.glyphs.last!
    #expect(abs(last.right - 80.0) < 1e-6)
}

@Test func justifyAllStretchesLastLineToFillBox() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 8,
                                  textAlign: .justify, lastLineAlign: .justify)]
    let l = layoutTextWithParagraphs("ab cd ef", maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    let last = l.glyphs.last!
    #expect(abs(last.right - 100.0) < 1.0)
}

@Test func justifyTwoLinesFirstFillsSecondRagged() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 17, textAlign: .justify)]
    let l = layoutTextWithParagraphs("ab cd ef gh ij kl",
                                      maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.lines.count >= 2)
    let line0 = l.lines[0]
    let line0Right = l.glyphs[line0.glyphStart..<line0.glyphEnd]
        .map { $0.right }.max() ?? 0
    #expect(line0Right > 80)
    let lastLine = l.lines.last!
    let lastRight = l.glyphs[lastLine.glyphStart..<lastLine.glyphEnd]
        .map { $0.right }.max() ?? 0
    #expect(lastRight <= 100 + 1e-6)
}

@Test func justifyPreservesCharCount() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let segs = [ParagraphSegment(charStart: 0, charEnd: 17, textAlign: .justify)]
    let l = layoutTextWithParagraphs("ab cd ef gh ij kl",
                                      maxWidth: 100, fontSize: 16,
                                      paragraphs: segs, measure: m)
    #expect(l.charCount == 17)
    #expect(l.glyphs.count == 17)
}

/// A hyphenated paragraph lays out by the per-character widths too (each
/// character in its own tspan's face), as Rust's `layout_inner` does for its
/// hyphenating path: here "information" is twice as wide as the measurer says.
/// At 20 per character only "infor" (100) and the hyphen (10) fit after
/// "go " (30) in 150; at the measurer's 10 the break would come later. The
/// twin of jas_dioxus `a_hyphenated_line_draws_its_hyphen_in_the_broken_words_tspan`.
@Test func aHyphenatedLayoutPlacesEachCharacterByItsOwnWidth() {
    let m: (String) -> Double = { Double($0.count) * 10.0 }
    let widths = Array(repeating: 10.0, count: 3) + Array(repeating: 20.0, count: 11)
    let segs = [ParagraphSegment(charStart: 0, charEnd: 14, hyphenate: true)]
    let l = layoutTextWithParagraphs("go information", maxWidth: 150, fontSize: 16,
                                     paragraphs: segs, measure: m, perCharWidths: widths)
    #expect(l.lines.count == 2)
    #expect(l.lines[0].trailingHyphen, "line 1 breaks inside the word")
    #expect(l.lines[0].end == 8, "only \"infor\" fits at its own width: \(l.lines[0].end)")
    guard l.lines.count == 2 else { return }
    let x = { (i: Int) in l.glyphs.first(where: { $0.idx == i && $0.line == (i < 8 ? 0 : 1) })?.x ?? -1 }
    #expect(x(4) - x(3) == 20, "a bold character advances its own width")
    #expect(x(9) - x(8) == 20, "the tail too")
    #expect(l.glyphs.last(where: { $0.line == 0 })?.x == 130, "the hyphen follows the prefix at its own width")
    // CONTROL: unhyphenated, the same widths already place the characters.
    let plain = layoutTextWithParagraphs("go information", maxWidth: 150, fontSize: 16,
                                         paragraphs: [ParagraphSegment(charStart: 0, charEnd: 14)],
                                         measure: m, perCharWidths: widths)
    #expect(plain.glyphs.first(where: { $0.idx == 4 })!.x - plain.glyphs.first(where: { $0.idx == 3 })!.x == 20)
}

/// Row 703: `letterWidths` pairs whole extended grapheme clusters (Swift `Character`s),
/// matching Rust `letter_widths` and Chrome 159.
@Test func letterWidthsMeasuresByGraphemeCluster() {
    let join: (String) -> Double = { s in
        switch s {
        case "क्षि": return 30.7
        case "हि": return 23.4
        case "न्दी": return 32.0
        case "हिन्दी": return 55.4
        case "👨\u{200d}👩\u{200d}👧": return 30.0
        case "👨\u{200d}👩\u{200d}👧a": return 46.7
        case "a": return 16.7
        case "น้ำ": return 34.1
        case "f": return 8.3
        case "e\u{0301}": return 16.7
        case "s": return 15.0
        case "fe\u{0301}": return 24.5
        case "e\u{0301}s": return 30.7
        case "\n": return 0.0
        default:
            return s.unicodeScalars.reduce(0.0) { $0 + (($1 == "\n" || $1 == "\u{200d}") ? 0.0 : 18.0) }
        }
    }
    let wKshi = letterWidths("क्षि", join)
    #expect(wKshi.count == 1 && abs(wKshi[0] - 30.7) < 1e-6)
    let wFam = letterWidths("👨\u{200d}👩\u{200d}👧a", join)
    #expect(wFam.count == 2 && abs(wFam.reduce(0, +) - 46.7) < 1e-6)
    let wHi = letterWidths("हिन्दी", join).map { ($0 * 10).rounded() / 10 }
    #expect(wHi == [23.4, 32.0])
    let wThai = letterWidths("น้ำ", join).map { ($0 * 10).rounded() / 10 }
    #expect(wThai == [34.1])
    let wKern = letterWidths("fe\u{0301}s", join).map { ($0 * 10).rounded() / 10 }
    #expect(wKern == [7.8, 15.7, 15.0])
    let wNl = letterWidths("क्षि\nक्षि", join).map { ($0 * 10).rounded() / 10 }
    #expect(wNl == [30.7, 0.0, 30.7])
}

/// Row 709: invisible format characters receive 0 letter-spacing, matching Chrome 159
/// (HTML, canvas, SVG) and CoreText; visible clusters, spaces, NBSP, combining marks,
/// and ZWJ emoji remain unchanged.
@Test func addGraphemeSpacingSkipsInvisibleFormatCharacters() {
    let cases: [(String, Int)] = [
        ("ab", 2),
        ("e\u{0301}a", 2),
        ("co\u{00AD}op", 4),
        ("a\u{200B}b", 2),
        ("a\u{2060}b", 2),
        ("a\u{FEFF}b", 2),
        ("\u{200E}a\u{200F}", 1),
        ("a\u{202A}b\u{202C}", 2),
        ("a\u{202B}b\u{202D}c\u{202E}d", 4),
        ("a\u{2066}b\u{2067}c\u{2068}d\u{2069}", 4),
        ("a\u{061C}b", 2),
        ("a\u{2061}b\u{2062}c\u{2063}d\u{2064}e", 5),
        ("a\u{180E}b\u{206A}c\u{206F}d", 4),
        ("a\u{115F}b\u{3164}c\u{FFA0}d\u{FFFC}e", 5),
        ("\u{200C}a", 1),
        ("\u{200D}\u{1F467}", 1),
        ("a\u{200C}b", 2),
        ("a\u{200D} b", 3),
        ("a\u{00A0}b", 3),
        ("a b", 3),
        ("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}a", 2),
        ("क्षि", 1),
    ]
    let sp = 6.0
    for (text, wantCount) in cases {
        let zeros = Array(repeating: 0.0, count: text.count)
        let got = addGraphemeSpacing(text, widths: zeros, spacing: sp).reduce(0, +)
        #expect(abs(got - Double(wantCount) * sp) < 1e-9, "text=\(text.debugDescription): got \(got), want \(Double(wantCount) * sp)")
    }
    #expect(addGraphemeSpacing("a\u{00AD}b", widths: [10.0, 0.0, 10.0], spacing: 0.0) == [10.0, 0.0, 10.0])
    #expect(spacingAfter(["co\u{00AD}op"], sp) == [[sp, sp, 0.0, sp, sp]])
    #expect(spacingAfter(["a", "\u{200B}b"], sp) == [[sp], [0.0, sp]])
    #expect(spacingAfter(["\u{200E}a", "\u{200F}"], sp) == [[0.0, sp], [0.0]])
}
