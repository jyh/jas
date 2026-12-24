import AppKit
import CoreGraphics
import CoreText
import Foundation
import PDFKit
import Testing
@testable import JasLib

// Point-text `text-anchor` (PARAGRAPH.md §Storage): read, normalised
// (`start` is the empty default), written back only when set, and applied
// through ONE law, `Text.anchorShift`, by the bounds, the PDF export and
// the canvas. Twin of Rust's `text_anchor_codec_tests` (svg.rs), the PDF
// arm `an_anchored_text_is_shown_at_its_anchored_left` (pdf.rs), and the
// renderer changes of the same PR, on the same inputs.

private func anchorSvg(_ attrs: String, x: Int = 100, y: Int = 50, size: Int = 10,
                       content: String = "ABCD", w: Int = 200, h: Int = 100) -> String {
    #"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width=""#
        + "\(w)\" height=\"\(h)\"><text x=\"\(x)\" y=\"\(y)\" font-size=\"\(size)\" \(attrs)>\(content)</text></svg>"
}

private func textOf(_ doc: Document) -> Text? {
    for l in doc.layers {
        for c in l.children { if case .text(let t) = c { return t } }
    }
    return nil
}

private func textOf(_ attrs: String) -> Text? { textOf(svgToDocument(anchorSvg(attrs))) }

@Test func textAnchorMiddleAndEndAreReadAndStartIsTheDefault() {
    #expect(textOf(#"text-anchor="middle""#)?.textAnchor == "middle")
    #expect(textOf(#"text-anchor="end""#)?.textAnchor == "end")
    #expect(textOf(#"text-anchor="start""#)?.textAnchor == "")
    #expect(textOf("")?.textAnchor == "")
    #expect(textOf(#"text-anchor="sideways""#)?.textAnchor == "")
}

@Test func textAnchorIsWrittenBackAndReadAgain() {
    for a in ["middle", "end"] {
        let out = documentToSvg(svgToDocument(anchorSvg("text-anchor=\"\(a)\"")))
        #expect(out.contains("text-anchor=\"\(a)\""), "writer dropped `\(a)`:\n\(out)")
        #expect(documentToSvg(svgToDocument(out)) == out, "`\(a)` is a fixpoint")
    }
}

@Test func textAnchorNoAnchorWritesNoAttribute() {
    let out = documentToSvg(svgToDocument(anchorSvg(#"text-anchor="start""#)))
    #expect(!out.contains("text-anchor"))
}

/// The box a selection draws is where the glyphs are: its left edge is
/// `x + anchorShift(width)`, the width from the same measurer the bounds
/// always used. Start keeps today's box exactly.
@Test func textAnchorBoundsSitWhereTheAnchorPutsTheLine() {
    guard let start = textOf("") else { Issue.record("no text"); return }
    let (sx, sy, sw, sh) = start.bounds
    #expect(sw > 1, "a measured width: \(sw)")
    for (attrs, k) in [(#"text-anchor="middle""#, 0.5), (#"text-anchor="end""#, 1.0)] {
        guard let t = textOf(attrs) else { Issue.record("no text"); continue }
        let (x, y, w, h) = t.bounds
        #expect(abs(x - (sx - k * sw)) < 1e-9, "\(attrs): left \(x), expected \(sx - k * sw)")
        #expect(y == sy && w == sw && h == sh, "\(attrs): only x moves")
    }
}

/// The canonical JSON the cross-language corpus compares omits an unset
/// anchor, so every existing golden is unchanged, and carries a set one.
@Test func textAnchorCanonicalJsonCarriesOnlyASetAnchor() {
    let plain = documentToTestJson(svgToDocument(anchorSvg("", x: 1, y: 5, content: "A")))
    #expect(!plain.contains("text_anchor"), "\(plain)")
    let set = documentToTestJson(svgToDocument(anchorSvg(#"text-anchor="end""#, x: 1, y: 5, content: "A")))
    #expect(set.contains(#""text_anchor":"end""#), "\(set)")
    #expect(documentToTestJson(testJsonToDocument(set)) == set, "JSON round trip")
}

/// An anchored point text is shown with its line's left edge where the
/// anchor puts it. Measured in the exported PDF itself (PDFKit's glyph
/// selection), against the start-anchored export of the same text, so the
/// glyph side bearing cancels: the shift must be `k * w`, `w` the width the
/// bounds report.
@Test func textAnchorPdfShowsAnAnchoredTextAtItsAnchoredLeft() {
    func glyphLeft(_ attrs: String) -> (Double, Double)? {
        let doc = svgToDocument(anchorSvg(attrs, x: 120, y: 260, size: 12, content: "HELLO", w: 400, h: 400))
        guard let t = textOf(doc),
              let pdf = PDFDocument(data: documentToPdf(doc)),
              let page = pdf.page(at: 0),
              let sel = pdf.findString("HELLO", withOptions: []).first
        else { return nil }
        return (Double(sel.bounds(for: page).minX), t.bounds.2)
    }
    guard let (l0, w) = glyphLeft("") else { Issue.record("no HELLO in the start PDF"); return }
    #expect(w > 1, "measured width \(w)")
    for (anchor, k) in [("middle", 0.5), ("end", 1.0)] {
        guard let (l, _) = glyphLeft("text-anchor=\"\(anchor)\"") else {
            Issue.record("no HELLO in the \(anchor) PDF"); continue
        }
        #expect(abs((l0 - l) - k * w) < 0.5, "\(anchor): shifted \(l0 - l), want \(k * w)")
    }
}

// MARK: - Canvas

private let canvasW = 300, canvasH = 80

/// The leftmost inked column of `t` drawn through `drawElement`, or nil.
private func inkLeft(_ t: Text) -> Int? {
    let bytes = canvasW * canvasH * 4
    let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: bytes)
    defer { buf.deallocate() }
    buf.initialize(repeating: 0, count: bytes)
    guard let ctx = CGContext(data: buf, width: canvasW, height: canvasH, bitsPerComponent: 8,
                              bytesPerRow: canvasW * 4, space: CGColorSpaceCreateDeviceRGB(),
                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
    drawElement(ctx, .text(t))
    for x in 0..<canvasW {
        for y in 0..<canvasH where buf[(y * canvasW + x) * 4 + 3] > 64 { return x }
    }
    return nil
}

/// The canvas draws each point-text line from its anchored origin: the ink
/// moves left by `k * w` against the start-anchored draw of the same text.
@Test func textAnchorCanvasDrawsAnAnchoredLineFromItsAnchoredLeft() {
    func t(_ attrs: String) -> Text? {
        textOf(svgToDocument(anchorSvg(attrs, x: 200, y: 20, size: 20, content: "HELLO", w: 300, h: 80)))
    }
    guard let s = t(""), let l0 = inkLeft(s) else { Issue.record("start drew no ink"); return }
    let w = s.bounds.2
    for (attrs, k) in [(#"text-anchor="middle""#, 0.5), (#"text-anchor="end""#, 1.0)] {
        guard let a = t(attrs), let l = inkLeft(a) else { Issue.record("\(attrs) drew no ink"); continue }
        #expect(abs(Double(l0 - l) - k * w) <= 1.5, "\(attrs): ink moved \(l0 - l) px, want \(k * w)")
    }
}

// MARK: - The width is the widest line, bit for bit (row 414)

private func readFixture(_ rel: String) throws -> [String: Any] {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwiftDir = ((testsDir as NSString).deletingLastPathComponent as NSString).deletingLastPathComponent
    let root = ((jasSwiftDir as NSString).appendingPathComponent("..") as NSString).standardizingPath
    let path = "\(root)/test_fixtures/\(rel)"
    let data = try #require(FileManager.default.contents(atPath: path), "read \(path)")
    return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}

/// A point text's bounds are `(x + anchorShift(wmax), y, wmax, h)`, `wmax` the
/// widest line's measured width, EXACTLY, under every anchor. The box the
/// union of the per-line boxes describes is the same box, but computing its
/// width as `right - left` gives `(x + w) - x`, which is not `w` at the last
/// bit for many `x` (kent's grid on the reference: 'a' at x 10, size 10.5,
/// read 6.3 before and 6.300000000000001 after). Rust and the reference read
/// the same shared grid, so the three ports agree at the last bit.
///
/// The subject is LOADED: the grid must contain cases where `(x + w) - x != w`
/// with this machine's real font widths, or the test fails rather than pass
/// on inputs that cannot tell the two formulas apart.
@Test func pointTextBoundsWidthIsTheWidestLineBitForBit() throws {
    let fx = try readFixture("text_bounds/point_text_widths.json")
    let contents = try #require(fx["contents"] as? [String])
    let xs = try #require(fx["x"] as? [Double])
    let sizes = try #require(fx["font_size"] as? [Double])
    let anchors = try #require(fx["text_anchor"] as? [String])
    let y = try #require(fx["y"] as? Double)
    let combinations = try #require(fx["combinations"] as? Int)
    var loaded = 0, cases = 0
    for c in contents {
        let lines = c.split(separator: "\n", omittingEmptySubsequences: false)
        for x in xs {
            for size in sizes {
                for anchor in anchors {
                    let t = Text(x: x, y: y, content: c, fontSize: size, textAnchor: anchor)
                    let wmax = lines
                        .map { renderedTextWidth(String($0), family: t.fontFamily, weight: t.fontWeight,
                                                 style: t.fontStyle, size: size) }
                        .max() ?? 0
                    let (bx, by, bw, bh) = t.bounds
                    cases += 1
                    if (x + wmax) - x != wmax { loaded += 1 }
                    #expect(bw == wmax, "\(c.debugDescription) x \(x) size \(size) anchor '\(anchor)': width \(bw), widest line \(wmax)")
                    #expect(bx == x + t.anchorShift(wmax), "\(c.debugDescription) x \(x) anchor '\(anchor)': left \(bx)")
                    #expect(by == y && bh == size + Double(lines.count - 1) * (size * 120 / 100))
                }
            }
        }
    }
    #expect(cases == combinations, "ran \(cases) of the fixture's \(combinations) combinations")
    #expect(loaded > 0, "no case in the grid separates (x + w) - x from w: the subject is not loaded")
    print("ROW414-GRID cases=\(cases) loaded=\(loaded)")
}

/// Runs `test_fixtures/text_bounds/styled_point_text_bounds.json` — point-text
/// bounds for tracked, kerned, scaled, shifted, styled, uppercased, and
/// paragraph-indented text across Rust, Swift, and Python.
@Test func styledPointTextBoundsFollowTheLaw() throws {
    let fx = try readFixture("text_bounds/styled_point_text_bounds.json")
    let cases = try #require(fx["cases"] as? [[String: Any]])
    #expect(cases.count >= 9)
    func plainCw(_ size: Double) -> Double {
        Text(x: 0, y: 0, content: "a", fontFamily: "Courier New", fontSize: size).bounds.2
    }
    let cw30 = plainCw(30), cw21 = plainCw(21), cw60 = plainCw(60)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let inner = try #require(c["svg"] as? String)
        let doc = svgToDocument(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\" width=\"400\" height=\"400\"><g>\(inner)</g></svg>"
        )
        let (bx, by, bw, bh) = doc.layers[0].children[0].bounds
        let wantL = try #require(c["left_base"] as? Double) + (try #require(c["left_cw30"] as? Double)) * cw30
        let wantT = try #require(c["top"] as? Double)
        let wantW = try #require(c["width_base"] as? Double)
            + (try #require(c["width_cw30"] as? Double)) * cw30
            + (try #require(c["width_cw21"] as? Double)) * cw21
            + (try #require(c["width_cw60"] as? Double)) * cw60
        let wantH = try #require(c["height"] as? Double)
        #expect(abs(bx - wantL) < 1e-3, "\(name): left \(bx), want \(wantL)")
        #expect(abs(by - wantT) < 1e-3, "\(name): top \(by), want \(wantT)")
        #expect(abs(bw - wantW) < 1e-3, "\(name): width \(bw), want \(wantW)")
        #expect(abs(bh - wantH) < 1e-3, "\(name): height \(bh), want \(wantH)")
    }
}

/// Runs `test_fixtures/text_bounds/letter_spacing_graphemes.json` — letter-spacing
/// follows extended grapheme clusters (UAX #29), not Unicode scalars, across
/// point bounds (`movedLettersBox`), `textPerCharWidths`, area `paintedBox`, and CoreText `.kern`.
@Test func letterSpacingFollowsGraphemeClusters() throws {
    let fx = try readFixture("text_bounds/letter_spacing_graphemes.json")
    let spacingEm = try #require(fx["spacing_em"] as? Double)
    let fontSizeSvg = try #require(fx["font_size_svg"] as? String)
    let cases = try #require(fx["cases"] as? [[String: Any]])
    #expect(cases.count >= 35)

    func loadText(_ text: String, ls: String = "", anchor: String = "") -> Text {
        var attrs = "x=\"16\" y=\"64\" font-family=\"Arial\" font-size=\"\(fontSizeSvg)\""
        if !ls.isEmpty { attrs += " letter-spacing=\"\(ls)\"" }
        if !anchor.isEmpty { attrs += " text-anchor=\"\(anchor)\"" }
        let doc = svgToDocument(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\" width=\"400\" height=\"400\"><g><text \(attrs)>\(text)</text></g></svg>"
        )
        guard case .text(let t) = doc.layers[0].children[0] else {
            fatalError("expected Text")
        }
        return t
    }

    for c in cases {
        let name = try #require(c["name"] as? String)
        let text = try #require(c["text"] as? String)
        let wantSpacings = Double(try #require(c["expected_spacings"] as? Int))
        let lsAttr = "\(spacingEm)em"

        let plain = loadText(text)
        let zero = loadText(text, ls: "0em")
        let spaced = loadText(text, ls: lsAttr)

        // 0-spacing control: bit-for-bit identical to unspaced.
        #expect(Element.text(zero).bounds == Element.text(plain).bounds, "\(name): 0em must equal unspaced")

        let spacingPx = spacingEm * spaced.fontSize
        // Compare against pairwise letterWidths (the law that lays a spaced line
        // out), matching Rust `cross_language_test::letter_spacing_follows_grapheme_clusters`
        // so contextual Arabic shaping does not distort the spacing delta.
        let laidW = textPerCharWidths(plain.tspans, element: plain, spacing: 0.0).reduce(0, +)
        let spacedW = Element.text(spaced).bounds.2
        let gotSpacings = (spacedW - laidW) / spacingPx
        #expect(abs(gotSpacings - wantSpacings) < 1e-4, "\(name): bounds spacings=\(gotSpacings), want \(wantSpacings)")

        // Centred line's left shifts by half the added grapheme spacing.
        let midPlain = loadText(text, anchor: "middle")
        let midSpaced = loadText(text, ls: lsAttr, anchor: "middle")
        let wantShift = -0.5 * wantSpacings * spacingPx
        let gotShift = Element.text(midSpaced).bounds.0 - (midPlain.x - laidW / 2.0)
        #expect(abs(gotShift - wantShift) < 1e-4, "\(name): middle shift=\(gotShift), want \(wantShift)")

        // textPerCharWidths (CanvasSubwindow.swift:1429)
        let wNoLig = textPerCharWidths(plain.tspans, element: plain, spacing: 0.0)
        let wSpaced = textPerCharWidths(spaced.tspans, element: spaced, spacing: spacingPx)
        let perCharSpacings = (wSpaced.reduce(0, +) - wNoLig.reduce(0, +)) / spacingPx
        #expect(abs(perCharSpacings - wantSpacings) < 1e-4, "\(name): textPerCharWidths spacings=\(perCharSpacings), want \(wantSpacings)")

        // Type on a path: textPerCharWidths(_:element: TextPath) advance matches expected_spacings.
        let lineD: [PathCommand] = [.moveTo(0, 0), .lineTo(2000, 0)]
        let tpPlain = TextPath(
            d: lineD, tspans: plain.tspans, startOffset: 0.0,
            fontFamily: plain.fontFamily, fontSize: plain.fontSize,
            fontWeight: plain.fontWeight, fontStyle: plain.fontStyle,
            letterSpacing: ""
        )
        let tpSpaced = TextPath(
            d: lineD, tspans: spaced.tspans, startOffset: 0.0,
            fontFamily: spaced.fontFamily, fontSize: spaced.fontSize,
            fontWeight: spaced.fontWeight, fontStyle: spaced.fontStyle,
            letterSpacing: lsAttr
        )
        let tpPlainW = textPerCharWidths(tpPlain.tspans, element: tpPlain).reduce(0, +)
        let tpSpacedW = textPerCharWidths(tpSpaced.tspans, element: tpSpaced).reduce(0, +)
        let tpSpacings = (tpSpacedW - tpPlainW) / spacingPx
        #expect(abs(tpSpacings - wantSpacings) < 1e-4, "\(name): TextPath spacings=\(tpSpacings), want \(wantSpacings)")

        // Area text paintedBox (Element.swift:2644): box wide enough for grapheme-spaced
        // line must NOT wrap onto a second line.
        let wrapW = laidW + (wantSpacings + 0.5) * spacingPx
        var areaPlain = plain; areaPlain.width = wrapW; areaPlain.height = 1.0
        var areaSpaced = spaced; areaSpaced.width = wrapW; areaSpaced.height = 1.0
        let pbPlain = try #require(paintedBox(.text(areaPlain), NullResolver()))
        let pbSpaced = try #require(paintedBox(.text(areaSpaced), NullResolver()))
        #expect(abs(pbSpaced.height - pbPlain.height) < 1e-4, "\(name): area paintedBox wrapped unexpectedly (plainH=\(pbPlain.height), spacedH=\(pbSpaced.height))")
    }
}

/// Row 701 (b): Mac CoreText selective `.kern` via `attributedWithSpacing`
/// leaves the 7 cursive/joined scripts connected (0 added advance) while
/// spacing Latin, Hebrew, Adlam, and spaces by `kernPx` per cluster.
@Test func coreTextSelectiveKernSkipsJoinedScripts() {
    let font = CTFontCreateWithName("Arial" as CFString, 30, nil)
    let base: [NSAttributedString.Key: Any] = [.font: font]
    func width(_ s: String, _ kern: Double) -> Double {
        let attr = attributedWithSpacing(s, baseAttrs: base, kernPx: kern)
        return Double(CTLineGetTypographicBounds(CTLineCreateWithAttributedString(attr), nil, nil, nil))
    }
    let cases: [(String, String, Double)] = [
        ("latin", "abc", 30.0),
        ("arabic", "سلام", 0.0),
        ("arabic_digits", "١٢٣", 0.0),
        ("syriac", "ܫܠܡ", 0.0),
        ("nko", "ߒߞߏ", 0.0),
        ("mongolian", "ᠮᠣᠩ", 0.0),
        ("phagspa", "ꡀꡁꡂ", 0.0),
        ("mandaic", "ࡌࡀࡍ", 0.0),
        ("rohingya", "𐴌𐴟𐴇", 0.0),
        ("hebrew", "שלום", 40.0),
        ("adlam", "𞤀𞤣𞤤", 30.0),
        ("mixed", "سلام abc", 40.0),
        ("arabic_space_arabic", "سلام عالم", 10.0),
    ]
    for (name, text, wantDelta) in cases {
        let delta = width(text, 10.0) - width(text, 0.0)
        #expect(abs(delta - wantDelta) < 0.05, "\(name): CoreText delta=\(delta), want \(wantDelta)")
    }
}

/// Runs `test_fixtures/text_bounds/virama_joined_clusters.json` (Row 710, including 701 (c)):
/// virama-joined Indic/Sinhala clusters that the face shapes as one glyph are measured,
/// drawn on a path, turned, and spaced as one piece while unjoined virama pairs stay
/// separate and caret boundaries (Row 708) stay UAX #29.
@Test func viramaJoinedClustersCorpus() throws {
    let fx = try readFixture("text_bounds/virama_joined_clusters.json")
    let spacingPx = try #require(fx["spacing_px"] as? Double)
    let cases = try #require(fx["cases"] as? [[String: Any]])
    #expect(cases.count >= 24)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let text = try #require(c["text"] as? String)
        let uax = try #require(c["uax_clusters"] as? [String])
        let wantShaped = try #require(c["expected_shaped"] as? [String])
        let wantSpacings = Double(try #require(c["expected_spacings"] as? Int))
        let wholeW = try #require(c["whole_width"] as? Double)
        let rawWidths = try #require(c["widths"] as? [String: Any])
        var table: [String: Double] = [:]
        for (k, v) in rawWidths {
            if let d = v as? Double { table[k] = d }
            else if let i = v as? Int { table[k] = Double(i) }
        }
        let faceMeasure: (String) -> Double = { s in
            if let w = table[s] { return w }
            return s.unicodeScalars.reduce(0.0) { $0 + (table[String($1)] ?? 10.0) }
        }

        // 1. Shaped clusters join only when the face joins after a virama.
        let gotShaped = shapedLetters(text, faceMeasure).map(\.text)
        #expect(gotShaped == wantShaped, "\(name): shaped=\(gotShaped), want \(wantShaped)")

        // 2. Non-joining face control: every string stays at UAX #29 Character clusters.
        let linear: (String) -> Double = { Double($0.unicodeScalars.count) * 10.0 }
        let gotLinear = shapedLetters(text, linear).map(\.text)
        #expect(gotLinear == uax, "\(name): linear face must not join: \(gotLinear) vs \(uax)")

        // 3. letterWidths sums to wholeW (exact on 3-cluster conjuncts) with no negative width.
        let ws = letterWidths(text, faceMeasure)
        #expect(ws.count == text.count, "\(name): letterWidths count")
        let wsSum = ws.reduce(0, +)
        #expect(abs(wsSum - wholeW) < 1e-3, "\(name): sum(letterWidths)=\(wsSum), want \(wholeW)")
        #expect(ws.allSatisfy { $0 >= -1e-6 }, "\(name): negative width in \(ws)")

        // 4. Spacing follows shaped clusters; 0 spacing is bit-for-bit identical.
        #expect(addShapedSpacing(text, widths: ws, spacing: 0.0, faceMeasure) == ws)
        let spaced = addShapedSpacing(text, widths: ws, spacing: spacingPx, faceMeasure)
        let gotSpacings = (spaced.reduce(0, +) - wsSum) / spacingPx
        #expect(abs(gotSpacings - wantSpacings) < 1e-6, "\(name): spacings=\(gotSpacings), want \(wantSpacings)")

        // 5. Caret invariance (Row 708): layoutText still indexes every UAX #29 Character.
        let lay = layoutText(text, maxWidth: 0.0, fontSize: 30.0, measure: faceMeasure, perCharWidths: ws)
        #expect(lay.glyphs.count == text.count, "\(name): caret glyph count moved")

        // 6. Scale invariance (Row 710): at a hundredth of its size (and 0.01 px, w / 3000)
        // the same letters shape identically.
        let smallMeasure: (String) -> Double = { s in
            if let w = table[s] { return w / 3000.0 }
            return s.unicodeScalars.reduce(0.0) { $0 + (table[String($1)] ?? 10.0) / 3000.0 }
        }
        let gotSmall = shapedLetters(text, smallMeasure).map(\.text)
        #expect(gotSmall == wantShaped, "\(name) at 0.01 px: \(gotSmall), want \(wantShaped)")
    }

    // 7. Styled-range cuts from the shared corpus (`cuts`): `spaced_ends` are scalar indices;
    // map each to the whole-text `Character` that holds it via `wholeLetterOwners`.
    let cuts = try #require(fx["cuts"] as? [[String: Any]])
    #expect(cuts.count >= 5)
    for cut in cuts {
        let cname = try #require(cut["name"] as? String)
        let runs = try #require(cut["runs"] as? [String])
        let rawW = try #require(cut["widths"] as? [String: Any])
        var tbl: [String: Double] = [:]
        for (k, v) in rawW {
            if let d = v as? Double { tbl[k] = d }
            else if let i = v as? Int { tbl[k] = Double(i) }
        }
        let face: (String) -> Double = { s in
            tbl[s] ?? (10.0 * Double(s.unicodeScalars.count))
        }
        let measurers: [(String) -> Double] = runs.map { _ in face }
        let got = shapedSpacingAfterRuns(runs, measurers, spacing: 6.0)
        let whole = runs.joined()
        let owners = wholeLetterOwners(whole)
        let spacedEnds = try #require(cut["spaced_ends"] as? [Int])
        let wantLetters = Set(spacedEnds.map { owners[$0] })
        let want = (0..<whole.count).map { wantLetters.contains($0) ? 6.0 : 0.0 }
        #expect(got == want, "cut \(cname): got \(got), want \(want)")
    }
}

/// Row 716 (Mac half): Spaced text in faces with standard ligatures (`Hoefler Text`,
/// `Didot`, `Baskerville`) must disable ligatures (`.ligature = 0` beside `.kern`) in
/// both flat (`attributedWithSpacing`) and styled (`styledLineAttributedString`) paths,
/// as well as measurement (`makeMeasurer(..., ligatures: false)`), while unspaced text
/// keeps its ligatures intact. Widths are pinned beside Chrome 159.
@Test func spacedLigaturesBreakInCoreTextAndMatchChrome() {
    func glyphCount(_ attr: NSAttributedString) -> Int {
        let line = CTLineCreateWithAttributedString(attr)
        let runs = CTLineGetGlyphRuns(line) as? [CTRun] ?? []
        return runs.reduce(0) { $0 + CTRunGetGlyphCount($1) }
    }
    func lineWidth(_ attr: NSAttributedString) -> Double {
        let line = CTLineCreateWithAttributedString(attr)
        return Double(CTLineGetTypographicBounds(line, nil, nil, nil))
    }

    // (family, text, unspacedMaxGlyphs, spacedGlyphs, chromeSpaced5Width)
    let cases: [(String, String, Int, Int, Double)] = [
        ("Hoefler Text", "ffi", 1, 3, 53.00),
        ("Hoefler Text", "fi",  1, 2, 34.61),
        ("Didot",        "ffi", 2, 3, 53.89),
        ("Didot",        "fi",  1, 2, 35.56),
        ("Baskerville",  "ffi", 2, 3, 47.08),
        ("Baskerville",  "fi",  1, 2, 30.84),
    ]

    for (family, text, unspacedMaxGlyphs, spacedGlyphs, chromeWidth) in cases {
        let font = CTFontCreateWithName(family as CFString, 40, nil)
        let base: [NSAttributedString.Key: Any] = [.font: font]

        // 1. Flat path: `attributedWithSpacing`
        let flatPlain = attributedWithSpacing(text, baseAttrs: base, kernPx: 0)
        let flatSpaced = attributedWithSpacing(text, baseAttrs: base, kernPx: 5.0)
        #expect(glyphCount(flatPlain) <= unspacedMaxGlyphs,
                "\(family) \(text) unspaced flat must keep ligature (got \(glyphCount(flatPlain)) glyphs)")
        #expect(glyphCount(flatSpaced) == spacedGlyphs,
                "\(family) \(text) spaced flat must break ligature to \(spacedGlyphs) glyphs (got \(glyphCount(flatSpaced)))")
        let flatW = lineWidth(flatSpaced)
        #expect(abs(flatW - chromeWidth) < 0.25,
                "\(family) \(text) spaced flat width \(flatW) differs from Chrome 159 (\(chromeWidth))")

        // 2. Styled tspan path: `styledLineAttributedString`
        let tv = Text(
            x: 0, y: 40,
            tspans: [Tspan(id: 0, content: text, fontFamily: family, fontSize: 40)],
            fontFamily: family, fontSize: 40
        )
        let scalarRange = 0..<text.unicodeScalars.count
        let styledPlain = styledLineAttributedString(
            tv, shown: [text], lineScalarRange: scalarRange,
            effectiveFs: 40, parentItalicFlag: false, kernPx: 0
        )
        let styledSpaced = styledLineAttributedString(
            tv, shown: [text], lineScalarRange: scalarRange,
            effectiveFs: 40, parentItalicFlag: false, kernPx: 5.0
        )
        #expect(glyphCount(styledPlain) <= unspacedMaxGlyphs,
                "\(family) \(text) unspaced styled must keep ligature (got \(glyphCount(styledPlain)) glyphs)")
        #expect(glyphCount(styledSpaced) == spacedGlyphs,
                "\(family) \(text) spaced styled must break ligature to \(spacedGlyphs) glyphs (got \(glyphCount(styledSpaced)))")
        let styledW = lineWidth(styledSpaced)
        #expect(abs(styledW - chromeWidth) < 0.25,
                "\(family) \(text) spaced styled width \(styledW) differs from Chrome 159 (\(chromeWidth))")

        // 3. Measurer parity (`makeMeasurer(..., ligatures: false)` + N*kernPx == flatW)
        let noLigW = makeMeasurer(family: family, weight: "normal", style: "normal", size: 40, ligatures: false)(text)
        let expectedMeasured = noLigW + Double(text.count) * 5.0
        #expect(abs(flatW - expectedMeasured) < 0.1,
                "\(family) \(text) spaced width \(flatW) vs measurer \(expectedMeasured)")
    }
}

// MARK: - Row 770: text-anchor on <textPath>

private func textPathOf(_ doc: Document) -> TextPath? {
    for l in doc.layers {
        for c in l.children { if case .textPath(let tp) = c { return tp } }
    }
    return nil
}

private func inkLeftTextPath(_ tp: TextPath, w: Int = 320, h: Int = 80) -> Int? {
    let bytes = w * h * 4
    let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: bytes)
    defer { buf.deallocate() }
    buf.initialize(repeating: 0, count: bytes)
    guard let ctx = CGContext(data: buf, width: w, height: h, bitsPerComponent: 8,
                              bytesPerRow: w * 4, space: CGColorSpaceCreateDeviceRGB(),
                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
    drawElement(ctx, .textPath(tp))
    for x in 0..<w {
        for y in 0..<h where buf[(y * w + x) * 4 + 3] > 64 { return x }
    }
    return nil
}

@Test @MainActor func textPathTextAnchorCodecAndRoundtrip() throws {
    let fx = try readFixture("svg_css/spellings.json")
    let cases = try #require(fx["cases"] as? [[String: Any]])
    let pair = try #require(cases.first { ($0["name"] as? String) == "textpath_text_anchor_middle_and_end_percent_and_length" })
    let got = documentToTestJson(svgToDocument(try #require(pair["svg"] as? String)))
    let want = documentToTestJson(svgToDocument(try #require(pair["twin"] as? String)))
    #expect(got == want)
    #expect(got.components(separatedBy: #""text_anchor":"middle""#).count - 1 == 2)
    #expect(got.components(separatedBy: #""text_anchor":"end""#).count - 1 == 3)
    #expect(documentToTestJson(testJsonToDocument(got)) == got)

    for anchor in ["middle", "end"] {
        let src = #"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14" text-anchor="\#(anchor)"><textPath path="M10 50L190 50" startOffset="50%">HILHIL</textPath></text></svg>"#
        let out = documentToSvg(svgToDocument(src))
        #expect(out.contains("text-anchor=\"\(anchor)\""), "writer dropped `\(anchor)`:\n\(out)")
        #expect(documentToSvg(svgToDocument(out)) == out, "`\(anchor)` is a fixpoint")
    }
    let plain = svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14" text-anchor="start"><textPath path="M10 50L190 50" startOffset="50%">HILHIL</textPath></text></svg>"#)
    #expect(!documentToSvg(plain).contains("text-anchor"))
    #expect(!documentToTestJson(plain).contains("text_anchor"))
}

@Test func textPathTextAnchorCanvasShiftsInkLeft() throws {
    func tp(_ anchor: String, _ off: String, _ tracking: Int = 0) -> TextPath? {
        let ta = (anchor.isEmpty ? "" : " text-anchor=\"\(anchor)\"") + (tracking == 0 ? "" : " letter-spacing=\"\(tracking)\"")
        let src = #"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="80"><text font-family="Helvetica" font-size="20"\#(ta)><textPath path="M0 50L320 50" startOffset="\#(off)">HELLO</textPath></text></svg>"#
        return textPathOf(svgToDocument(src))
    }
    guard let s = tp("", "50%"), let l0 = inkLeftTextPath(s) else {
        Issue.record("start TextPath drew no ink"); return
    }
    let measure = makeMeasurer(family: s.fontFamily, weight: s.fontWeight, style: s.fontStyle, size: s.fontSize)
    let w = letterWidths(s.content, measure).reduce(0, +)
    #expect(w > 20, "measured advance \(w)")
    for (anchor, k) in [("middle", 0.5), ("end", 1.0)] {
        for off in ["50%", "160"] {
            guard let a = tp(anchor, off), let l = inkLeftTextPath(a) else {
                Issue.record("\(anchor) \(off) drew no ink"); continue
            }
            #expect(abs(Double(l0 - l) - k * w) <= 2.0,
                    "\(anchor) \(off): ink moved \(l0 - l) px, want \(k * w)")
        }
    }
    // Tracking of 10 px, 7.5 pt, stands after every letter, the last one too, as in Chrome.
    let spaced = w + 5 * 7.5
    func left(_ anchor: String) throws -> Int {
        let e = try #require(tp(anchor, "50%", 10))
        return try #require(inkLeftTextPath(e))
    }
    let t0 = try left("")
    for (anchor, k) in [("middle", 0.5), ("end", 1.0)] {
        let l = try left(anchor)
        #expect(abs(Double(t0 - l) - k * spaced) <= 2.0, "\(anchor) tracked: ink moved \(t0 - l) px, want \(k * spaced)")
    }
    if let endZero = tp("end", "0%") {
        #expect(inkLeftTextPath(endZero) == nil, "end at 0% draws nothing")
    }
}
