import AppKit
import Testing
@testable import JasLib

/// A face sets some letters closer (AV), and a line is drawn so. Each letter is laid
/// out where it is drawn (TYPE_TOOL.md, "Where the lines and the caret are"). The
/// judge is the platform's own setting of the line. Rust's readers are
/// `a_kerned_line_is_laid_out_as_it_is_drawn` and `the_caret_stands_by_a_kerned_letter`.

private let black = Fill(color: .black)

/// Where the platform draws each letter of a line set whole, and where the line ends.
/// (Its caret offsets are another thing: they stand halfway into a closer pair.)
private func places(_ parts: [(String, NSFont)], spacing: Double = 0) -> [Double] {
    let line = NSMutableAttributedString()
    for (s, f) in parts {
        line.append(NSAttributedString(string: s, attributes: spacing == 0 ? [.font: f] : [.font: f, .kern: spacing, .ligature: 0]))
    }
    let set = CTLineCreateWithAttributedString(line)
    let glyphs = (CTLineGetGlyphRuns(set) as! [CTRun]).flatMap { run in
        let n = CTRunGetGlyphCount(run)
        var at = [CGPoint](repeating: .zero, count: n)
        CTRunGetPositions(run, CFRange(location: 0, length: 0), &at)
        return at.map { Double($0.x) }
    }
    return glyphs + [Double(CTLineGetTypographicBounds(set, nil, nil, nil))]
}

private func font(_ family: String, _ size: Double, bold: Bool = false) -> NSFont {
    resolveFont(family: family, weight: bold ? "bold" : "normal", italic: false, size: size)
}

@Test func aLetterIsLaidOutWhereItIsDrawn() {
    let words = "AVATAR Type To We"
    var kerned = 0
    for family in ["Arial", "Helvetica Neue", "Times New Roman", "sans-serif"] {
        let f = font(family, 24), b = font(family, 24, bold: true)
        if words.reduce(0, { $0 + places([(String($1), f)]).last! }) > places([(words, f)]).last! + 3 { kerned += 1 }
        let styled = [Tspan(id: 0, content: "AV"), Tspan(id: 1, content: "AT", textDecoration: ["underline"]), Tspan(id: 2, content: "AV To", fontWeight: "bold"), Tspan(id: 3, content: " We")]
        for (name, tspans, spacing, want) in [
            ("plain", [Tspan(id: 0, content: words)], "", places([(words, f)])),
            ("tracked", [Tspan(id: 0, content: words)], "0.1em", places([(words, f)], spacing: 2.4)),
            ("styled", styled, "", places([("AVAT", f), ("AV To", b), (" We", f)])),
        ] {
            let got = textAsDrawn(Text(x: 0, y: 0, tspans: tspans, fontFamily: family, fontSize: 24, letterSpacing: spacing, fill: black)).layout.glyphs
            let edges = got.map(\.x) + [got.last!.right]
            #expect(edges.count == want.count && zip(edges, want).allSatisfy { abs($0 - $1) < 0.01 }, "\(family), \(name): \(edges)\nthe line: \(want)")
        }
    }
    #expect(kerned >= 3, "control: the faces kern")
}

/// Every letter of a tracked line has its space, also where the face has one sign for
/// several.
@Test func aTrackedLineHasNoSignForTwoLetters() {
    let of = { (ligatures: Bool) in makeMeasurer(family: "Helvetica Neue", weight: "normal", style: "normal", size: 24, ligatures: ligatures) }
    let text = Text(x: 0, y: 0, content: "offices", fontFamily: "Helvetica Neue", fontSize: 24, letterSpacing: "0.5em", fill: black)
    let end = textAsDrawn(text).layout.glyphs.last!.right
    #expect(abs(end - (of(false)("offices") + 7 * 12)) < 0.01)
    let ink = inkRight(.text(text))
    #expect(abs(ink - (end - 12)) < 3, "the last letter ends at \(ink), and its line at \(end) with 12 after it")
}

/// A kerned line is drawn whole, on a line and in a frame; a justified one ends where
/// its frame does, its bold word in its own widths.
@MainActor @Test func aKernedLineIsDrawnAsThePlatformSetsIt() throws {
    let words = "AVATAR Type To We"
    let whole = try overWhite { cg in
        cg.translateBy(x: 0, y: 300); cg.scaleBy(x: 1, y: -1)
        cg.textMatrix = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: 0)
        cg.textPosition = CGPoint(x: 10, y: 10 + 0.8 * 24)
        CTLineDraw(CTLineCreateWithAttributedString(NSAttributedString(string: words, attributes: [.font: font("Arial", 24), .foregroundColor: NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 1)])), cg)
    }
    for width in [0.0, 280.0] {
        let got = try overWhite { cg in
            cg.translateBy(x: 0, y: 300); cg.scaleBy(x: 1, y: -1)
            drawElement(cg, .text(Text(x: 10, y: 10, content: words, fontFamily: "Arial", fontSize: 24, width: width, height: width, fill: black)))
        }
        #expect(zip(got, whole).filter { abs(Int($0) - Int($1)) > 2 }.isEmpty, "\(width) wide")
    }
    #expect(whole.contains { $0 < 50 }, "control: the line is there")
    let justified = Text(x: 10, y: 10, tspans: [
        Tspan(id: 0, content: "", jasRole: "paragraph", textAlign: "justify"),
        Tspan(id: 1, content: "AVATAR To "), Tspan(id: 2, content: "Wonderful", fontWeight: "bold"), Tspan(id: 3, content: " Type AVATAR Type We"),
    ], fontFamily: "Arial", fontSize: 24, width: 260, height: 120, fill: black)
    let layout = textAsDrawn(justified).layout, first = layout.glyphs.filter { $0.line == 0 }
    #expect(layout.lines.count > 1 && abs((first.map(\.right).max() ?? 0) - 260) < 0.01)
    let bold = layout.glyphs[10...18], own = places([("Wonderful", font("Arial", 24, bold: true))]).last!
    #expect(abs(bold.last!.right - bold.first!.x - own) < 0.01, "the bold word is as wide as bold letters are")
}

/// The words of a plain justified line are drawn where the layout has them: its first
/// line reaches the frame's right edge, as a line set whole does not.
@Test func aPlainJustifiedLineReachesItsFrame() {
    let of = { (align: String) in
        Element.text(Text(x: 0, y: 0, tspans: [Tspan(id: 0, content: "", jasRole: "paragraph", textAlign: align), Tspan(id: 1, content: "HHHH HHHH HHHHHHHHHHHHHH")],
                          fontFamily: "Helvetica", fontSize: 20, width: 220, height: 24, fill: black))
    }
    let (left, justified) = (inkRight(of("left")), inkRight(of("justify")))
    #expect(left < 205 && abs(justified - 220) < 3, "left to \(left), justified to \(justified)")
}

/// The caret along a path stands where the letters are drawn: each range in its face,
/// in its case, with the spacing.
@Test func theWidthsOfAPathAreItsLetters() {
    let path = TextPath(d: [.moveTo(0, 50), .lineTo(400, 50)], tspans: [Tspan(id: 0, content: "av"), Tspan(id: 1, content: "to", fontSize: 30)],
                        fontFamily: "Arial", fontSize: 20, textTransform: "uppercase", letterSpacing: "0.1em", fill: black)
    let widths = pathLetterWidths(path)
    let small = places([("AV", font("Arial", 20))]), large = places([("TO", font("Arial", 30))])
    let want = [small[1], small[2] - small[1], large[1], large[2] - large[1]]
    #expect(zip(widths, want).allSatisfy { abs($0.width - $1) < 0.01 && abs($0.after - 2) < 0.01 }, "\(widths) \(want)")
}

/// Row 826: a letter is turned as the path is at its own middle (TYPE_TOOL.md), not towards
/// the place where it ends; row 821: a jump between two pieces is no part of the path. Each
/// letter is drawn as it is on a straight path. Rust's reader is
/// `a_letter_on_a_path_is_turned_as_the_path_is_at_its_middle`.
@Test func aLetterOnAPathIsTurnedAsThePathIsAtItsMiddle() {
    let drawn = { (d: [PathCommand], start: Double) in
        picture(.textPath(TextPath(d: d, content: "H", startOffset: start, fontFamily: "Helvetica", fontSize: 40, fill: black)))
    }
    let wide = pathLetterWidths(TextPath(d: [.moveTo(0, 0), .lineTo(9, 0)], content: "H", fontFamily: "Helvetica", fontSize: 40, fill: black))[0].width
    #expect(wide / 2 < 20 && wide > 20, "control: the letter reaches over 20 points, and its middle does not")
    let straight = drawn([.moveTo(20, 40), .lineTo(280, 40)], 0)
    #expect(straight.contains { $0 != straight[0] }, "control: the letter is there")
    #expect(drawn([.moveTo(20, 40), .lineTo(40, 40), .lineTo(40, 280)], 0) == straight, "at a corner")
    #expect(drawn([.moveTo(20, 40), .lineTo(40, 40), .moveTo(20, 20), .lineTo(200, 20)], 0) == straight, "at the end of a piece")
    #expect(drawn([.moveTo(20, 40), .lineTo(60, 40), .moveTo(100, 40), .lineTo(300, 40)], 0.5) == drawn([.moveTo(60, 40), .lineTo(300, 40)], 0.5), "half of the way along two pieces")
    // A letter whose middle is past the end of the path is not drawn, though it begins on it.
    let letters = { (content: String, long: Double) in
        picture(.textPath(TextPath(d: [.moveTo(20, 40), .lineTo(20 + long, 40)], content: content, fontFamily: "Helvetica", fontSize: 40, fill: black)))
    }
    #expect(letters("HH", wide * 1.6) != letters("H", wide * 1.6), "control: the second letter's middle is on the path")
    #expect(letters("HH", wide * 1.4) == letters("H", wide * 1.4), "the second letter's middle is past the end")
    // A path of no length has no letter, not even one whose middle is where it begins.
    let centred = { (d: [PathCommand]) in
        picture(.textPath(TextPath(d: d, content: "H", fontFamily: "Helvetica", fontSize: 40, textAnchor: "middle", fill: black)))
    }
    #expect(centred([.moveTo(60, 40), .lineTo(61, 40)]).contains { $0 != straight[0] }, "control: on a short path the letter is there")
    #expect(!centred([.moveTo(60, 40)]).contains { $0 != straight[0] }, "a point alone")
}

/// An element as it is drawn, at four pixels a point, 300 points by 50.
private func picture(_ elem: Element) -> [UInt8] {
    let (w, h) = (1200, 200)
    var buf = [UInt8](repeating: 0, count: w * h * 4)
    buf.withUnsafeMutableBytes { raw in
        let ctx = CGContext(data: raw.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.translateBy(x: 0, y: CGFloat(h)); ctx.scaleBy(x: 4, y: -4)
        drawElement(ctx, elem)
    }
    return buf
}

/// The right end of an element's ink.
private func inkRight(_ elem: Element) -> Double {
    let (w, h) = (1200, 200), buf = picture(elem)
    return Double((0..<w).last { x in (0..<h).contains { y in buf[(y * w + x) * 4 + 3] > 0 } } ?? 0) / 4
}

/// Row 712: a mark that begins a range is part of the letter before it, and the two are
/// spaced once, as the web and the reference count them. The Mac gave each range's own
/// letters a spacing, so an accent in a range of its own pushed on what follows.
@Test func aMarkThatBeginsARangeIsSpacedWithItsLetter() {
    let one = [Tspan(id: 0, content: "e\u{301}s"), Tspan(id: 1, content: "x", fontWeight: "bold")]
    let two = [Tspan(id: 0, content: "e"), Tspan(id: 1, content: "\u{301}s", fontWeight: "bold"), Tspan(id: 2, content: "x")]
    func text(_ t: [Tspan], _ spacing: Double) -> Double {
        textPerCharWidths(t, element: Text(x: 0, y: 0, tspans: t, fontFamily: "Helvetica", fontSize: 20), spacing: spacing).reduce(0, +)
    }
    func path(_ t: [Tspan], _ spacing: String) -> TextPath {
        TextPath(d: [.moveTo(5, 40), .lineTo(195, 40)], tspans: t, startOffset: 0, fontFamily: "Helvetica", fontSize: 20,
                 letterSpacing: spacing, fill: Fill(color: .black))
    }
    for t in [one, two] {
        #expect(abs(text(t, 6) - text(t, 0) - 18) < 1e-9, "three letters of a text, \(t.count) ranges")
        let on = { pathLetterWidths(path(t, $0)).reduce(0) { $0 + $1.width + $1.after } }
        #expect(abs(on("0.3em") - on("") - 18) < 1e-9, "three letters on a path, \(t.count) ranges")
        // As it is drawn: the last letter stands two spacings on.
        let far = inkRight(.textPath(path(t, "0.3em"))) - inkRight(.textPath(path(t, "")))
        #expect(abs(far - 12) <= 1, "the x on the path moved \(far), \(t.count) ranges")
    }
}

/// Row 719, as it is drawn: two flags and a letter on a path, cut into ranges in all
/// sixteen ways, are three letters, and the last stands two spacings on. A range that
/// begins inside a flag pairs its letters another way, and the Mac lost a spacing there.
@Test func aCutThroughAFlagOnAPathKeepsEverySpacing() {
    let scalars = Array("\u{1F1FA}\u{1F1F8}\u{1F1E8}\u{1F1E6}a".unicodeScalars)
    var wrong: [String] = []
    for mask in 0..<(1 << (scalars.count - 1)) {
        var parts = [""]
        for (i, scalar) in scalars.enumerated() {
            parts[parts.count - 1].unicodeScalars.append(scalar)
            if mask >> i & 1 == 1 { parts.append("") }
        }
        let ranges = parts.enumerated().map { Tspan(id: UInt32($0), content: $1) }
        let right = ["", "0.3em"].map { spacing in
            inkRight(.textPath(TextPath(d: [.moveTo(5, 40), .lineTo(295, 40)], tspans: ranges, startOffset: 0, fontFamily: "Helvetica",
                                        fontSize: 20, letterSpacing: spacing, fill: Fill(color: .black))))
        }
        if right[0] < 20 || abs(right[1] - right[0] - 12) > 1 { wrong.append("\(parts): \(right)") }
    }
    #expect(wrong.isEmpty, "\(wrong.count) of 16 cuts: \(wrong)")
}

/// Row 719: a letter of two characters moves nothing that comes after it. The same text
/// with `\u{E9}` and with `e\u{301}` is one picture: on its second line, where a line's
/// first scalar and its first letter are two numbers, and in a range that is turned,
/// where each letter is looked up by its place in the whole text.
@Test func aLetterOfTwoCharactersMovesNothingAfterIt() {
    func drawn(_ e: String, _ turn: Double?) -> [UInt8] {
        let ranges = [Tspan(id: 0, content: e + "a"), Tspan(id: 1, content: e + "b\n" + e + "c", fontWeight: "bold"),
                      Tspan(id: 2, content: e + "d", rotate: turn)]
        return picture(.text(Text(x: 5, y: 2, tspans: ranges, fontFamily: "Arial", fontSize: 18, fill: black)))
    }
    for turn in [nil, 20.0] {
        let one = drawn("\u{E9}", turn), two = drawn("e\u{301}", turn)
        #expect(one.contains { $0 > 0 }, "nothing is drawn, turned \(String(describing: turn))")
        #expect(one == two, "two pictures, turned \(String(describing: turn))")
    }
    #expect(drawn("\u{E9}", nil) != drawn("\u{E9}", 20), "the last range is not turned")
}

/// Row 701 (b) in a line of ranges: a joined letter is given no spacing, its neighbours are.
@Test func aJoinedLetterInAStyledLineIsNotSpaced() {
    let v = Text(x: 0, y: 0, tspans: [Tspan(id: 0, content: "\u{0645}a"), Tspan(id: 1, content: "b\u{0628}", fontWeight: "bold")],
                 fontFamily: "Arial", fontSize: 20)
    let line = styledLineAttributedString(v, shown: v.tspans.map(\.content), lineScalarRange: 0..<4,
                                          effectiveFs: 20, parentItalicFlag: false, kernPx: 5)
    let kerns = (0..<line.length).map { (line.attribute(.kern, at: $0, effectiveRange: nil) as? NSNumber)?.doubleValue ?? 0 }
    #expect(kerns == [0, 5, 5, 0])
}

/// The layout of a text with a range moved along its line (`dx`, in the range's own size)
/// moves that range's every letter, the first too, and none before it.
@Test func aMovedRangeMovesFromItsFirstLetter() {
    let v = Text(x: 0, y: 0, tspans: [Tspan(id: 0, content: "ab"), Tspan(id: 1, content: "cd", dx: 1)], fontFamily: "Arial", fontSize: 20)
    let layout = textAsDrawn(v, measurer: { 10 * Double($0.count) }).layout
    #expect(layout.glyphs.map(\.x) == [0, 10, 40, 50])
    #expect(layout.lines.map(\.width) == [60])
}

/// A line that ends where a range does ends in that range: its hyphen is turned with it.
@Test func aLineThatEndsWithARangeIsOfThatRange() {
    #expect((1...6).map { rangeOfLineEnd([0, 0, 2, 5], $0) } == [1, 1, 2, 2, 2, nil])
}
