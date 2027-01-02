import Foundation

// MARK: - Pure word-wrap text layout
//
// Mirrors `text_layout.rs` / `text_layout.ml` / `text_layout.py`. Given a
// string, an optional max width, a font size, and a measurer closure, lay
// out glyphs into lines and expose cursor/hit-test queries. The layout is
// driven entirely from char indices and the caller-supplied measurer —
// there is no AppKit dependency, so the same code is exercised by
// host-side tests with a deterministic stub measurer.
//
// The "mirrors" claim holds for ASCII only, and the unit is why: a char
// index here is a Swift `Character` (a grapheme cluster), whereas
// `text_layout.rs` indexes a Rust `char` and `text_layout.py` indexes a
// Python `str` element — both of which are Unicode SCALARS. Measured with
// char_width 10 via the roundtrip harness: "ae\u{301}b" gives charCount 3
// here against 4 in Rust and in the reference, and the ZWJ family emoji
// U+1F468 U+200D U+1F469 U+200D U+1F467 gives 1 against 5. Total line
// advance agrees (40 and 50) because the injected measurer counts scalars
// — see CorpusTextMeasure.swift — so it is the per-glyph subdivision and
// every index derived from it that diverge. Recorded as a coverage gap in
// scripts/corpus_manifest.json (text-index-unit); closing it means moving
// TextEditSession/TypeTool/TypeOnPathTool onto scalar indices in the same
// sweep, since they do their cursor arithmetic in `Character` counts too.

public struct TextGlyph {
    public let idx: Int
    public let line: Int
    public var x: Double
    public var right: Double
    public var baselineY: Double
    public var top: Double
    public let height: Double
    public var isTrailingSpace: Bool
}

public struct LineInfo {
    public let start: Int
    public let end: Int
    public let hardBreak: Bool
    public var top: Double
    public var baselineY: Double
    public let height: Double
    public var width: Double
    /// Index range into `TextLayout.glyphs` for this line. Filled in
    /// at the end of `layoutText` so cursor/hit_test can slice in
    /// O(line) instead of filtering the whole glyph vector.
    public var glyphStart: Int = 0
    public var glyphEnd: Int = 0
    /// True when the line was wrapped at a hyphenation breakpoint
    /// inside a word — the renderer must append a visible hyphen
    /// glyph at the line's end. The synthetic hyphen advance is
    /// already baked into the line's last visible glyph's `right`.
    public var trailingHyphen: Bool = false
}

public struct TextLayout {
    public var glyphs: [TextGlyph]
    public var lines: [LineInfo]
    public let fontSize: Double
    public let charCount: Int
}

private func isSpaceChar(_ c: Character) -> Bool {
    // Match Rust's `char::is_whitespace` (Unicode-aware). Any Character
    // whose scalars are all whitespace counts; \n is handled separately
    // as a hard break before this is consulted.
    c != "\n" && c.unicodeScalars.allSatisfy { $0.properties.isWhitespace }
}

// Unicode 16/17 Canonical_Combining_Class == 9 (Virama) scalars, shared across
// Python, Rust, and Swift so Indic/Sinhala virama-joining matches on every host.
private let viramaScalars: Set<UInt32> = [
    0x094D, 0x09CD, 0x0A4D, 0x0ACD, 0x0B4D, 0x0BCD, 0x0C4D, 0x0CCD, 0x0D3B, 0x0D3C,
    0x0D4D, 0x0DCA, 0x0E3A, 0x0EBA, 0x0F84, 0x1039, 0x103A, 0x1714, 0x1715, 0x1734,
    0x17D2, 0x1A60, 0x1B44, 0x1BAA, 0x1BAB, 0x1BF2, 0x1BF3, 0x2D7F, 0xA806, 0xA82C,
    0xA8C4, 0xA953, 0xA9C0, 0xAAF6, 0xABED, 0x10A3F, 0x11046, 0x11070, 0x1107F, 0x110B9,
    0x11133, 0x11134, 0x111C0, 0x11235, 0x112EA, 0x1134D, 0x113CE, 0x113CF, 0x113D0, 0x11442,
    0x114C2, 0x115BF, 0x1163F, 0x116B6, 0x1172B, 0x11839, 0x1193D, 0x1193E, 0x119E0, 0x11A34,
    0x11A47, 0x11A99, 0x11C3F, 0x11D44, 0x11D45, 0x11D97, 0x11F41, 0x11F42, 0x1612F,
]

public func isViramaScalar(_ scalar: Unicode.Scalar) -> Bool {
    viramaScalars.contains(scalar.value) || scalar.properties.canonicalCombiningClass.rawValue == 9
}

// The Gurmukhi letters that have a form below the letter before them.
private let gurmukhiBelow: Set<UInt32> = [
    0x0A17, 0x0A1A, 0x0A1F, 0x0A20, 0x0A24, 0x0A25,
    0x0A26, 0x0A28, 0x0A2E, 0x0A2F, 0x0A30, 0x0A35, 0x0A39,
]

// Signs of class 9 that never make one sign of two letters: the Thai and Lao dots,
// the Tibetan halanta and the Myanmar asat.
private let neverJoinsVirama: Set<UInt32> = [0x0E3A, 0x0EBA, 0x0F84, 0x103A]

/// Whether the script lets two clusters be one sign: the first ends in a virama
/// (a joiner after it aside) and the two are such a pair. A face's kerning after a
/// virama is no join, and widths alone cannot tell the two apart.
private func scriptJoins(_ first: String, _ second: String) -> Bool {
    let scalars = Array(first.unicodeScalars)
    var end = scalars.count
    while end > 0 && scalars[end - 1].value == 0x200D { end -= 1 }
    guard end > 0, let secondFirst = second.unicodeScalars.first else { return false }
    let sign = scalars[end - 1]
    guard isViramaScalar(sign) else { return false }
    let before: UInt32? = end >= 2 ? scalars[end - 2].value : nil
    switch sign.value {
    case 0x0BCD: // Tamil: ksha, and shri with either letter (by scalars: `hasPrefix` goes by
        // whole characters, and a non-joiner after the vowel is part of its character)
        return (before == 0x0B95 && secondFirst.value == 0x0BB7)
            || ((before == 0x0BB8 || before == 0x0BB6)
                && second.unicodeScalars.starts(with: "\u{0BB0}\u{0BC0}".unicodeScalars))
    case 0x0DCA: // Sinhala: only with a joiner
        return end != scalars.count
    case 0x0A4D: // Gurmukhi: only the 13 consonants that have a below-base form
        return gurmukhiBelow.contains(secondFirst.value)
    default:
        return !neverJoinsVirama.contains(sign.value)
    }
}

/// Whether the face makes one sign of a pair that its script lets join: together
/// they are not as wide as the two apart, by a share of them, so at any size.
private func faceJoins(_ first: String, _ second: String, _ of: (String) -> Double) -> Bool {
    let apart = of(first) + of(second)
    return abs(of(first + second) - apart) > 0.001 * apart
}

private func shapedLettersMemo(_ text: String, _ of: (String) -> Double) -> [(start: Int, count: Int, text: String)] {
    let chars = Array(text)
    guard !chars.isEmpty else { return [] }
    if !text.unicodeScalars.contains(where: isViramaScalar) {
        return chars.enumerated().map { ($0.offset, 1, String($0.element)) }
    }
    var out: [(start: Int, count: Int, text: String)] = []
    for (i, ch) in chars.enumerated() {
        let cur = String(ch)
        if let last = out.last,
           scriptJoins(last.text, cur),
           faceJoins(last.text, cur, of) {
            out[out.count - 1] = (last.start, last.count + 1, last.text + cur)
        } else {
            out.append((i, 1, cur))
        }
    }
    return out
}

/// Shaped letters of `text` as the face draws them: Swift UAX #29 `Character`
/// clusters merged when the script lets them join (`scriptJoins`) and the face
/// does (`faceJoins`). Caret boundaries (Row 708) stay on `Character` and do
/// not follow this rule.
public func shapedLetters(_ text: String, _ measure: (String) -> Double) -> [(start: Int, text: String)] {
    var said: [String: Double] = [:]
    func of(_ s: String) -> Double {
        if let w = said[s] { return w }
        let w = measure(s)
        said[s] = w
        return w
    }
    return shapedLettersMemo(text, of).map { ($0.start, $0.text) }
}

/// How much a line grows by each shaped letter of `text`: a shaped piece with
/// the one after it, less that one alone, as a face sets some pairs closer and
/// some as one sign (TYPE_TOOL.md, "Where the lines and the caret are"). The
/// last one, and one before a line break, is as wide as it is alone. Each
/// shaped piece's width stands on its first `Character` and `0.0` on any
/// continuation `Character`s of a virama-joined conjunct. Mirrors Rust `letter_widths`.
public func letterWidths(_ text: String, _ measure: (String) -> Double) -> [Double] {
    var said: [String: Double] = [:]
    func of(_ s: String) -> Double {
        if let w = said[s] { return w }
        let w = measure(s)
        said[s] = w
        return w
    }
    let pieces = shapedLettersMemo(text, of)
    var out: [Double] = []
    out.reserveCapacity(text.count)
    for (i, piece) in pieces.enumerated() {
        let a = piece.text
        let w: Double
        if i + 1 < pieces.count,
           a != "\n", a != "\r\n",
           pieces[i + 1].text != "\n", pieces[i + 1].text != "\r\n" {
            let b = pieces[i + 1].text
            w = of(a + b) - of(b)
        } else {
            w = of(a)
        }
        out.append(w)
        if piece.count > 1 {
            out.append(contentsOf: repeatElement(0.0, count: piece.count - 1))
        }
    }
    return out
}

private func isNoLetterSpacingScalar(_ scalar: Unicode.Scalar) -> Bool {
    let v = scalar.value
    return v == 0x00AD
        || v == 0x034F
        || v == 0x061C
        || (0x115F...0x1160).contains(v)
        || (0x17B4...0x17B5).contains(v)
        || v == 0x180E
        || (0x200B...0x200F).contains(v)
        || (0x202A...0x202E).contains(v)
        || (0x2060...0x206F).contains(v)
        || v == 0x3164
        || (0xFE00...0xFE0F).contains(v)
        || v == 0xFEFF || v == 0xFFA0 || v == 0xFFFC
}

private func isJoinedScriptScalar(_ scalar: Unicode.Scalar) -> Bool {
    // Row 701 (b) & row 739: the 7 cursive/joined scripts whose letter-spacing
    // Chrome 159 suppresses (Arabic, Syriac, N'Ko, Mandaic, Mongolian, Phags-pa,
    // Hanifi Rohingya), including their digits, script-specific punctuation,
    // Syriac U+1DFA, reversed punctuation (U+204F, U+2E41), Coptic epact digits
    // (U+102E1..102FB), and Rumi numerals (U+10E60..10E7E), excluding Inherited
    // combining marks (U+064B..0655, U+0670) and Common format marks (U+0605,
    // U+06DD, U+08E2) which Chrome spaces when standalone.
    let v = scalar.value
    return (0x0600...0x0604).contains(v)
        || (0x0606...0x064A).contains(v)
        || (0x0656...0x066F).contains(v)
        || (0x0671...0x06DC).contains(v)
        || (0x06DE...0x06FF).contains(v)
        || (0x0700...0x077F).contains(v)
        || (0x07C0...0x07FF).contains(v)
        || (0x0840...0x08E1).contains(v)
        || (0x08E3...0x08FF).contains(v)
        || (0x1800...0x18AF).contains(v)
        || v == 0x1DFA
        || v == 0x204F
        || v == 0x2E41
        || (0xA840...0xA87F).contains(v)
        || (0xFB50...0xFDCF).contains(v)
        || (0xFDF0...0xFDFF).contains(v)
        || (0xFE70...0xFEFC).contains(v)
        || (0x102E1...0x102FB).contains(v)
        || (0x10D00...0x10D3F).contains(v)
        || (0x10E60...0x10E7E).contains(v)
        || (0x10EC0...0x10EFF).contains(v)
        || (0x11660...0x1167F).contains(v)
        || (0x1EE00...0x1EEFF).contains(v)
}

/// Whether a grapheme cluster receives CSS letter-spacing: `false` when every
/// scalar in the cluster is an invisible format character (row 709 / row 739),
/// when the cluster starts with a joiner (ZWNJ/ZWJ) with optional combining
/// marks, or when the cluster's base belongs to one of Chrome 159's seven
/// cursive/joined scripts (row 701 (b) / row 739). Mirrors Rust
/// `cluster_gets_letter_spacing`.
public func characterGetsLetterSpacing(_ ch: Character) -> Bool {
    guard let first = ch.unicodeScalars.first else { return false }
    if first.value == 0x200C || first.value == 0x200D { return false }
    return !ch.unicodeScalars.allSatisfy(isNoLetterSpacingScalar)
        && !isJoinedScriptScalar(first)
}

/// Add `spacing` once per visible grapheme cluster in `text` (`widths.count == text.count`).
/// Clusters made solely of invisible format characters receive no spacing.
/// Mirrors Rust `add_grapheme_spacing` and Python `add_grapheme_spacing`.
public func addGraphemeSpacing(_ text: String, widths: [Double], spacing: Double) -> [Double] {
    guard spacing != 0.0 else { return widths }
    return zip(text, widths).map { ch, w in
        characterGetsLetterSpacing(ch) ? w + spacing : w
    }
}

/// Scalar offset where each whole-text `Character` of `whole` begins, plus the
/// total scalar count at the end (`result.count == whole.count + 1`).
public func wholeLetterScalarStarts(_ whole: String) -> [Int] {
    var starts: [Int] = []
    starts.reserveCapacity(whole.count + 1)
    var s = 0
    for ch in whole {
        starts.append(s)
        s += ch.unicodeScalars.count
    }
    starts.append(s)
    return starts
}

/// Maps each Unicode scalar index `0..<whole.unicodeScalars.count` to the index
/// of the whole-text `Character` (`0..<whole.count`) that owns it.
public func wholeLetterOwners(_ whole: String) -> [Int] {
    var owners: [Int] = []
    owners.reserveCapacity(whole.unicodeScalars.count)
    for (li, ch) in whole.enumerated() {
        for _ in ch.unicodeScalars {
            owners.append(li)
        }
    }
    return owners
}

/// Row 719: the boundary of each range of `ranges` in letters (`Character`s) of
/// the WHOLE concatenated text `ranges.joined()`, plus the end (`count + 1`
/// entries). Each edge is the first whole-text letter boundary at or after that
/// range's scalar start, so a letter cut by a range boundary belongs to the
/// range where it begins. Counts Unicode scalars — never subtracts two
/// per-range `Character.count`s (which drifts by more than one on cut flags).
public func wholeRangeEdges(_ ranges: [String]) -> [Int] {
    let whole = ranges.joined()
    let starts = wholeLetterScalarStarts(whole)
    let totalLetters = starts.count - 1
    var edges: [Int] = []
    edges.reserveCapacity(ranges.count + 1)
    var scalarPos = 0
    var li = 0
    for r in ranges {
        while li < totalLetters && starts[li] < scalarPos {
            li += 1
        }
        edges.append(li)
        scalarPos += r.unicodeScalars.count
    }
    edges.append(totalLetters)
    return edges
}

/// Per-letter letter-spacing across styled runs (`result.count == texts.joined().count`):
/// begin with every visible letter's end of the WHOLE text (`addGraphemeSpacing`), and
/// take away only the ends that stand strictly inside a face-joined virama piece of a
/// range. A range's own ends are never asked for, so a flag cut after its first half
/// keeps every spacing. Mirrors Rust `shaped_spacing_after_runs`.
func shapedSpacingAfterRuns(
    _ texts: [String],
    _ measurers: [(String) -> Double],
    spacing: Double
) -> [Double] {
    let whole = texts.joined()
    var out = addGraphemeSpacing(whole, widths: Array(repeating: 0.0, count: whole.count), spacing: spacing)
    guard spacing != 0.0, !whole.isEmpty, whole.unicodeScalars.contains(where: isViramaScalar) else {
        return out
    }
    let owners = wholeLetterOwners(whole)
    var runScalar = 0
    for (text, measure) in zip(texts, measurers) {
        if text.unicodeScalars.contains(where: isViramaScalar) {
            for (_, piece) in shapedLetters(text, measure) {
                let pChars = Array(piece)
                var pScalar = runScalar
                for (k, ch) in pChars.enumerated() {
                    if k + 1 < pChars.count, pScalar < owners.count {
                        out[owners[pScalar]] = 0.0
                    }
                    pScalar += ch.unicodeScalars.count
                }
                runScalar = pScalar
            }
        } else {
            runScalar += text.unicodeScalars.count
        }
    }
    return out
}

/// The same where each run has a spacing of its own: a letter in two runs has the one of
/// the run it ends in.
func shapedSpacingAfterRuns(_ texts: [String], _ measurers: [(String) -> Double], spacings: [Double]) -> [Double] {
    guard spacings.contains(where: { $0 != 0 }) else { return Array(repeating: 0, count: texts.joined().count) }
    var out = shapedSpacingAfterRuns(texts, measurers, spacing: 1)
    let owners = wholeLetterOwners(texts.joined())
    var own = Array(repeating: 0.0, count: out.count), scalar = 0
    for (text, spacing) in zip(texts, spacings) {
        for _ in text.unicodeScalars {
            own[owners[scalar]] = spacing
            scalar += 1
        }
    }
    for i in out.indices { out[i] *= own[i] }
    return out
}

/// Add `spacing` once per visible shaped letter in `text` (`widths.count == text.count`),
/// merging virama-joined clusters that `measure` joins and skipping invisible format
/// clusters (row 709) and joined cursive scripts (row 701 (b)). When `spacing == 0.0`,
/// returns `widths` unchanged. Mirrors Rust `add_shaped_spacing`.
public func addShapedSpacing(_ text: String, widths: [Double], spacing: Double, _ measure: (String) -> Double) -> [Double] {
    guard spacing != 0.0 else { return widths }
    let sp = withoutActuallyEscaping(measure) { escapingMeasure in
        shapedSpacingAfterRuns([text], [escapingMeasure], spacing: spacing)
    }
    return zip(widths, sp).map(+)
}
/// Run word-wrap layout on `content`. `maxWidth <= 0` disables wrapping.
///
/// `perCharWidths`, when provided, is a width-per-character array
/// (`content.count` entries) used in lieu of `measure` for individual
/// glyph and token widths. This is what lets the layout track tspan-
/// override fonts (e.g. a bold range produces wider glyphs) so that
/// downstream selection-highlight rectangles still align with the
/// rendered text. `measure` stays in the signature for the synthetic hyphen
/// and as the fallback when `perCharWidths` is `nil` (`letterWidths`).
public func layoutText(_ content: String,
                       maxWidth: Double,
                       fontSize: Double,
                       measure: (String) -> Double,
                       perCharWidths: [Double]? = nil,
                       firstLineExtra: Double = 0.0) -> TextLayout {
    layoutText(content, maxWidth: maxWidth, fontSize: fontSize, measure: measure,
               perCharWidths: perCharWidths, firstLineExtra: firstLineExtra, noBreak: [])
}

/// `layoutText` with the letters that have No Break (one flag for each letter, or
/// none at all).
private func layoutText(_ content: String,
                        maxWidth: Double,
                        fontSize: Double,
                        measure: (String) -> Double,
                        perCharWidths: [Double]?,
                        firstLineExtra: Double,
                        noBreak: [Bool]) -> TextLayout {
    let lineHeight = fontSize
    let ascent = fontSize * 0.8

    let chars = Array(content)
    let n = chars.count

    // First line is shifted right by `firstLineExtra` (positive for
    // indent; the negative-hanging case is handled by the segment
    // caller). To keep the first line from running past the right edge
    // we narrow the wrap width for line 0 only. Mirrors python's
    // `_line_max` in text_layout.py.
    func lineMax(_ ln: Int) -> Double {
        if maxWidth <= 0.0 { return maxWidth }
        if ln == 0 && firstLineExtra > 0.0 {
            return max(0.0, maxWidth - firstLineExtra)
        }
        return maxWidth
    }

    // Resolve per-character widths up front so the layout below can
    // index into a flat array regardless of which path the caller
    // populated. When the caller's array is wrong-length (transform
    // changed the char count) fall back to the measure closure.
    let widths: [Double] = {
        if let w = perCharWidths, w.count == n { return w }
        return letterWidths(content, measure)
    }()
    func tokenWidth(_ start: Int, _ end: Int) -> Double {
        var sum = 0.0
        for k in start..<end { sum += widths[k] }
        return sum
    }

    var glyphs: [TextGlyph] = []
    var lines: [LineInfo] = []

    var idx = 0
    var lineNo = 0
    var lineStart = 0
    var x: Double = 0.0

    func pushLine(_ start: Int, _ end: Int, _ hardBreak: Bool, _ width: Double) {
        let top = Double(lineNo) * lineHeight
        lines.append(LineInfo(start: start, end: end, hardBreak: hardBreak,
                              top: top, baselineY: top + ascent,
                              height: lineHeight, width: width))
    }

    func addGlyph(_ i: Int, _ ln: Int, _ gx: Double, _ gw: Double) {
        let top = Double(ln) * lineHeight
        glyphs.append(TextGlyph(idx: i, line: ln, x: gx, right: gx + gw,
                                baselineY: top + ascent, top: top, height: lineHeight,
                                isTrailingSpace: false))
    }

    while idx < n {
        let c = chars[idx]
        if c == "\n" {
            pushLine(lineStart, idx, true, x)
            lineNo += 1
            lineStart = idx + 1
            x = 0.0
            idx += 1
            continue
        }

        let isWs = isSpaceChar(c)
        var end = idx + 1
        while end < n && chars[end] != "\n" && (isSpaceChar(chars[end]) == isWs) {
            end += 1
        }
        if !isWs { end = heldWordEnd(noBreak, chars, end) }
        let tokenW = tokenWidth(idx, end)

        if isWs {
            for k in 0..<(end - idx) {
                let cw = widths[idx + k]
                addGlyph(idx + k, lineNo, x, cw)
                x += cw
            }
            idx = end
        } else {
            if maxWidth > 0.0 && x + tokenW > lineMax(lineNo) && x > 0.0 {
                // Mark trailing whitespace glyphs on the current line.
                for gi in 0..<glyphs.count {
                    if glyphs[gi].line == lineNo && isSpaceChar(chars[glyphs[gi].idx]) {
                        glyphs[gi].isTrailingSpace = true
                    }
                }
                pushLine(lineStart, idx, false, x)
                lineNo += 1
                lineStart = idx
                x = 0.0
            }
            if maxWidth > 0.0 && tokenW > lineMax(lineNo) && x == 0.0 {
                // Char-by-char break for an over-long token, but not between
                // two letters that both have No Break.
                for k in 0..<(end - idx) {
                    let cw = widths[idx + k]
                    if x > 0.0, let on = heldWidth(noBreak, widths, idx + k, idx, end),
                       x + on > lineMax(lineNo) {
                        pushLine(lineStart, idx + k, false, x)
                        lineNo += 1
                        lineStart = idx + k
                        x = 0.0
                    }
                    addGlyph(idx + k, lineNo, x, cw)
                    x += cw
                }
            } else {
                var curX = x
                for k in 0..<(end - idx) {
                    let cw = widths[idx + k]
                    addGlyph(idx + k, lineNo, curX, cw)
                    curX += cw
                }
                x = curX
            }
            idx = end
        }
    }

    pushLine(lineStart, n, false, x)
    if lines.isEmpty {
        lines.append(LineInfo(start: 0, end: 0, hardBreak: false,
                              top: 0, baselineY: ascent, height: lineHeight, width: 0))
    }
    // Sweep glyphs once to fill line glyph ranges. Glyphs are emitted
    // in line order so a single pass suffices.
    var gi = 0
    for li in 0..<lines.count {
        lines[li].glyphStart = gi
        while gi < glyphs.count && glyphs[gi].line == li { gi += 1 }
        lines[li].glyphEnd = gi
    }
    return TextLayout(glyphs: glyphs, lines: lines, fontSize: fontSize, charCount: n)
}

/// Hyphenation options for greedy (non-justify) layout. When passed
/// to `layoutTextWithHyphen`, the layout will try to break long
/// words at hyphenation candidates instead of wrapping the whole
/// word to the next line.
public struct HyphenOpts {
    public var minWord: Int
    public var minBefore: Int
    public var minAfter: Int
    /// When false, words starting with an uppercase letter are
    /// excluded from hyphenation (proper-noun protection).
    public var allowCapitalized: Bool

    public init(minWord: Int, minBefore: Int, minAfter: Int,
                allowCapitalized: Bool) {
        self.minWord = minWord
        self.minBefore = minBefore
        self.minAfter = minAfter
        self.allowCapitalized = allowCapitalized
    }
}

/// Variant of [`layoutText`] that consults hyphenation patterns when
/// a non-whitespace token doesn't fit on the current line. Used by
/// `layoutTextWithParagraphs` for non-justify segments where
/// `seg.hyphenate` is set.
///
/// Picks the *largest* prefix that still leaves room for a hyphen,
/// greedy-style. If no break fits, falls through to the standard
/// wrap-before-token. Words shorter than `minWord` chars and (when
/// `!allowCapitalized`) words starting with uppercase are skipped.
/// Sets `LineInfo.trailingHyphen = true` on the line where the
/// break occurred so the renderer can draw the visible hyphen.
public func layoutTextWithHyphen(_ content: String,
                                 maxWidth: Double,
                                 fontSize: Double,
                                 opts: HyphenOpts,
                                 measure: (String) -> Double,
                                 firstLineExtra: Double = 0.0,
                                 perCharWidths: [Double]? = nil,
                                 noBreak: [Bool] = []) -> TextLayout {
    let lineHeight = fontSize
    let ascent = fontSize * 0.8
    let chars = Array(content)
    let n = chars.count
    // Per-character widths (each character in its own tspan's face), as
    // `layoutText` takes them and Rust's `layout_inner` does on this path
    // too: a span's width is the sum of its characters'. A wrong-length
    // array falls back to the measure closure. The synthetic hyphen is
    // measured by the closure (the element's face) either way.
    let widths: [Double] = {
        if let w = perCharWidths, w.count == n { return w }
        return letterWidths(content, measure)
    }()
    func spanWidth(_ start: Int, _ end: Int) -> Double {
        var sum = 0.0
        for k in start..<end { sum += widths[k] }
        return sum
    }
    var glyphs: [TextGlyph] = []
    var lines: [LineInfo] = []
    var idx = 0
    var lineNo = 0
    var lineStart = 0
    var x: Double = 0

    // Narrow line 0's wrap width when the first line is indented, so the
    // first line breaks earlier instead of overflowing the right edge.
    // Mirrors python's `_line_max` in text_layout.py.
    func lineMax(_ ln: Int) -> Double {
        if maxWidth <= 0.0 { return maxWidth }
        if ln == 0 && firstLineExtra > 0.0 {
            return max(0.0, maxWidth - firstLineExtra)
        }
        return maxWidth
    }

    func pushLine(_ start: Int, _ end: Int, _ hardBreak: Bool, _ width: Double,
                  _ trailingHyphen: Bool) {
        let top = Double(lineNo) * lineHeight
        var info = LineInfo(start: start, end: end, hardBreak: hardBreak,
                            top: top, baselineY: top + ascent,
                            height: lineHeight, width: width)
        info.trailingHyphen = trailingHyphen
        lines.append(info)
    }
    func addGlyph(_ i: Int, _ ln: Int, _ gx: Double, _ gw: Double) {
        let top = Double(ln) * lineHeight
        glyphs.append(TextGlyph(idx: i, line: ln, x: gx, right: gx + gw,
                                baselineY: top + ascent, top: top,
                                height: lineHeight, isTrailingSpace: false))
    }

    while idx < n {
        let c = chars[idx]
        if c == "\n" {
            pushLine(lineStart, idx, true, x, false)
            lineNo += 1
            lineStart = idx + 1
            x = 0
            idx += 1
            continue
        }
        let isWs = isSpaceChar(c)
        var end = idx + 1
        while end < n && chars[end] != "\n" && (isSpaceChar(chars[end]) == isWs) {
            end += 1
        }
        if isWs {
            for k in 0..<(end - idx) {
                let cw = widths[idx + k]
                addGlyph(idx + k, lineNo, x, cw)
                x += cw
            }
            idx = end
            continue
        }
        end = heldWordEnd(noBreak, chars, end)
        let token = String(chars[idx..<end])
        let tokenW = spanWidth(idx, end)
        if maxWidth > 0 && x + tokenW > lineMax(lineNo) && x > 0 {
            // Hyphenation: try to split the token at a hyphenation
            // breakpoint that fits on the current line. Picks the
            // *largest* prefix that still leaves room for the hyphen,
            // greedy-style. If no break fits, falls through to the
            // standard wrap below.
            var hyphenSplit: (Int, Double)? = nil
            let tokenChars = Array(token)
            let startsCapital = tokenChars.first?.isUppercase ?? false
            let allowed = tokenChars.count >= opts.minWord
                && (noBreak.isEmpty || !noBreak[idx..<end].contains(true))
                && (opts.allowCapitalized || !startsCapital)
            if allowed {
                let breaks = hyphenate(token, patterns: enUsPatternsSample,
                                       minBefore: opts.minBefore,
                                       minAfter: opts.minAfter)
                let hyphenW = measure("-")
                let avail = lineMax(lineNo) - x
                // Try the largest valid break point first.
                for bi in stride(from: tokenChars.count - 1, through: 1, by: -1) {
                    if bi >= breaks.count || !breaks[bi] { continue }
                    let prefixW = spanWidth(idx, idx + bi)
                    if prefixW + hyphenW <= avail {
                        hyphenSplit = (bi, prefixW)
                        break
                    }
                }
            }
            if let (splitAt, _) = hyphenSplit {
                // Emit prefix glyphs on the current line, then the
                // synthetic hyphen, then wrap.
                for k in 0..<splitAt {
                    let cw = widths[idx + k]
                    addGlyph(idx + k, lineNo, x, cw)
                    x += cw
                }
                let hyphenW = measure("-")
                // Synthetic hyphen carries idx = split point so hit-
                // test still maps to a real char. The renderer
                // recognises trailingHyphen on the line and draws the
                // visible '-' here.
                addGlyph(idx + splitAt, lineNo, x, hyphenW)
                let lineW = x + hyphenW
                pushLine(lineStart, idx + splitAt, false, lineW, true)
                lineNo += 1
                lineStart = idx + splitAt
                x = 0
                idx = idx + splitAt
                // Place the tail at x=0 (or char-by-char if it overflows).
                let tailChars = Array(tokenChars[splitAt...])
                let tailW = spanWidth(idx, idx + tailChars.count)
                if maxWidth > 0 && tailW > lineMax(lineNo) {
                    for k in tailChars.indices {
                        let cw = widths[idx + k]
                        if x + cw > lineMax(lineNo) && x > 0 {
                            pushLine(lineStart, idx + k, false, x, false)
                            lineNo += 1
                            lineStart = idx + k
                            x = 0
                        }
                        addGlyph(idx + k, lineNo, x, cw)
                        x += cw
                    }
                } else {
                    var curX = x
                    for k in tailChars.indices {
                        let cw = widths[idx + k]
                        addGlyph(idx + k, lineNo, curX, cw)
                        curX += cw
                    }
                    x = curX
                }
                idx = end
                continue
            }
            // No hyphenation break fits — standard wrap-before-token.
            for gi in 0..<glyphs.count {
                if glyphs[gi].line == lineNo
                    && isSpaceChar(chars[glyphs[gi].idx]) {
                    glyphs[gi].isTrailingSpace = true
                }
            }
            pushLine(lineStart, idx, false, x, false)
            lineNo += 1
            lineStart = idx
            x = 0
        }
        if maxWidth > 0 && tokenW > lineMax(lineNo) && x == 0 {
            // Char-by-char break for an over-long token.
            for k in 0..<(end - idx) {
                let cw = widths[idx + k]
                if x > 0, let on = heldWidth(noBreak, widths, idx + k, idx, end),
                   x + on > lineMax(lineNo) {
                    pushLine(lineStart, idx + k, false, x, false)
                    lineNo += 1
                    lineStart = idx + k
                    x = 0
                }
                addGlyph(idx + k, lineNo, x, cw)
                x += cw
            }
        } else {
            var curX = x
            for k in 0..<(end - idx) {
                let cw = widths[idx + k]
                addGlyph(idx + k, lineNo, curX, cw)
                curX += cw
            }
            x = curX
        }
        idx = end
    }
    pushLine(lineStart, n, false, x, false)
    if lines.isEmpty {
        var info = LineInfo(start: 0, end: 0, hardBreak: false,
                            top: 0, baselineY: ascent, height: lineHeight,
                            width: 0)
        info.trailingHyphen = false
        lines.append(info)
    }
    var gi = 0
    for li in 0..<lines.count {
        lines[li].glyphStart = gi
        while gi < glyphs.count && glyphs[gi].line == li { gi += 1 }
        lines[li].glyphEnd = gi
    }
    return TextLayout(glyphs: glyphs, lines: lines, fontSize: fontSize, charCount: n)
}

public extension TextLayout {
    /// Visual line containing `cursor`.
    func lineForCursor(_ cursor: Int) -> Int {
        let nLines = lines.count
        for i in 0..<nLines {
            let l = lines[i]
            if cursor < l.end { return i }
            if cursor == l.end {
                if l.hardBreak { return i }
                if i == nLines - 1 { return i }
                return i + 1
            }
        }
        return nLines - 1
    }

    /// Where a line begins: its first letter's left edge, or, with no letter,
    /// where the first one would be (a line with none is as wide as it is in).
    func lineX(_ line: Int) -> Double {
        let l = lines[line]
        return l.glyphStart < l.glyphEnd ? glyphs[l.glyphStart].x : l.width
    }

    /// (x, baselineY, height) for the caret at `cursor`.
    func cursorXY(_ cursor: Int) -> (Double, Double, Double) {
        let cur = min(cursor, charCount)
        let lineNo = lineForCursor(cur)
        let line = lines[lineNo]
        let h = line.height
        let by = line.baselineY
        if cur == line.start { return (lineX(lineNo), by, h) }
        let lineGlyphs = glyphs[line.glyphStart..<line.glyphEnd]
        if cur >= line.end {
            return (lineGlyphs.last?.right ?? 0, by, h)
        }
        for g in lineGlyphs where g.idx == cur {
            return (g.x, by, h)
        }
        return (0, by, h)
    }

    func glyphsOnLine(_ lineNo: Int) -> [TextGlyph] {
        let l = lines[lineNo]
        return glyphs[l.glyphStart..<l.glyphEnd].filter { !$0.isTrailingSpace }
    }

    /// Map a (x, y) point in layout-local coordinates to a char cursor.
    func hitTest(_ x: Double, _ y: Double) -> Int {
        if lines.isEmpty { return 0 }
        var lineNo = lines.count - 1
        for i in 0..<lines.count {
            if y < lines[i].top + lines[i].height { lineNo = i; break }
        }
        let line = lines[lineNo]
        let gs = glyphsOnLine(lineNo)
        guard let first = gs.first else { return line.start }
        if x <= first.x { return line.start }
        for g in gs {
            let mid = (g.x + g.right) / 2
            if x < mid { return g.idx }
        }
        let last = gs.last!
        let lastVisible = last.idx + 1
        if line.hardBreak { return line.end }
        return max(line.start, min(lastVisible, line.end))
    }

    func cursorAtLineX(_ lineNo: Int, _ targetX: Double) -> Int {
        let line = lines[lineNo]
        let gs = glyphsOnLine(lineNo)
        guard let first = gs.first else { return line.start }
        if targetX <= first.x { return line.start }
        for g in gs {
            let mid = (g.x + g.right) / 2
            if targetX < mid { return g.idx }
        }
        return line.end
    }

    func cursorUp(_ cursor: Int) -> Int {
        let lineNo = lineForCursor(cursor)
        if lineNo == 0 { return 0 }
        let (x, _, _) = cursorXY(cursor)
        return cursorAtLineX(lineNo - 1, x)
    }

    func cursorDown(_ cursor: Int) -> Int {
        let lineNo = lineForCursor(cursor)
        if lineNo + 1 >= lines.count { return charCount }
        let (x, _, _) = cursorXY(cursor)
        return cursorAtLineX(lineNo + 1, x)
    }
}

/// Return `(min(a, b), max(a, b))`.
public func orderedRange(_ a: Int, _ b: Int) -> (Int, Int) {
    a <= b ? (a, b) : (b, a)
}

// MARK: - Phase 5 paragraph-aware layout

/// Horizontal alignment within a paragraph's effective box (the
/// box width minus left/right indents). Phase 10 lights up `.justify`
/// (area-text only — point text and text-on-path coerce back to
/// `.left` in `textAlignFrom`).
public enum TextAlign: Equatable {
    case left, center, right, justify
}

/// Per-paragraph layout constraints derived from the wrapper tspan
/// attributes (or panel defaults when there is no wrapper). All
/// indent / space values are in pixels.
public struct ParagraphSegment: Equatable {
    public var charStart: Int
    public var charEnd: Int
    public var leftIndent: Double
    public var rightIndent: Double
    /// `text-indent` — additional x offset on the *first* line only.
    /// Signed; negative produces a hanging indent. Phase 5 supports
    /// non-negative values; negative falls back to 0. Ignored when
    /// `listStyle` is non-nil per PARAGRAPH.md §Marker rendering.
    public var firstLineIndent: Double
    /// `jas:space-before` — extra vertical gap above this paragraph.
    /// Always 0 for the first paragraph in the element.
    public var spaceBefore: Double
    public var spaceAfter: Double
    public var textAlign: TextAlign
    /// `jas:list-style` — Phase 6. When non-nil, the paragraph is a
    /// list item: layout pushes every line by an extra `markerGap`
    /// (so the marker has room before the text) and ignores
    /// `firstLineIndent`. The marker glyph itself is drawn at
    /// `x = leftIndent` by the renderer.
    public var listStyle: String?
    /// Gap between marker and text. Phase 6 uses a fixed 12pt per
    /// PARAGRAPH.md §Marker rendering.
    public var markerGap: Double
    /// `jas:hanging-punctuation` — Phase 7. When true, hangable
    /// punctuation chars at line start / end offset outside the
    /// effective edge by their own advance width per PARAGRAPH.md
    /// §Hanging Punctuation. Alignment interaction: left-aligned
    /// hangs only left side, right-aligned only right side,
    /// centered both.
    public var hangingPunctuation: Bool
    // ── Phase 10: Justification dialog soft constraints ──
    /// `jas:word-spacing-{min,desired,max}` as percentages of a
    /// natural space. Defaults 80 / 100 / 133 per PARAGRAPH.md
    /// §Reset Panel. Used by `.justify` to derive glue stretch /
    /// shrink for the every-line composer.
    public var wordSpacingMin: Double
    public var wordSpacingDesired: Double
    public var wordSpacingMax: Double
    /// `text-align-last` mapped from the wrapper attr. Only consulted
    /// when `textAlign == .justify`. The last line aligns per this
    /// value; `.justify` flushes the last line to both edges
    /// (JUSTIFY_ALL).
    public var lastLineAlign: TextAlign
    // ── Phase 10: Hyphenation dialog wiring ──
    public var hyphenate: Bool
    public var hyphenateMinWord: Int
    public var hyphenateMinBefore: Int
    public var hyphenateMinAfter: Int
    /// 0 (Better Spacing) ... 6 (Fewer Hyphens). Maps to per-hyphen
    /// penalty value in the composer.
    public var hyphenateBias: Int
    /// `jas:hyphenate-capitalized` — when false (the default in
    /// professional illustration, page-layout and word processing
    /// applications), proper nouns and other
    /// words starting with an uppercase letter are NOT broken at
    /// hyphenation candidates. Avoids breaks like "T-rump".
    public var hyphenateCapitalized: Bool
    /// The ranges of the whole text whose letters have `jas:no-break`, in
    /// order (TEXT_LAYOUT.md, *Letters held together*).
    public var noBreak: [Range<Int>]

    public init(charStart: Int = 0, charEnd: Int = 0,
                leftIndent: Double = 0, rightIndent: Double = 0,
                firstLineIndent: Double = 0,
                spaceBefore: Double = 0, spaceAfter: Double = 0,
                textAlign: TextAlign = .left,
                listStyle: String? = nil, markerGap: Double = 0,
                hangingPunctuation: Bool = false,
                wordSpacingMin: Double = 80,
                wordSpacingDesired: Double = 100,
                wordSpacingMax: Double = 133,
                lastLineAlign: TextAlign = .left,
                hyphenate: Bool = false,
                hyphenateMinWord: Int = 6,
                hyphenateMinBefore: Int = 2,
                hyphenateMinAfter: Int = 2,
                hyphenateBias: Int = 0,
                hyphenateCapitalized: Bool = false,
                noBreak: [Range<Int>] = []) {
        self.charStart = charStart
        self.charEnd = charEnd
        self.leftIndent = leftIndent
        self.rightIndent = rightIndent
        self.firstLineIndent = firstLineIndent
        self.spaceBefore = spaceBefore
        self.spaceAfter = spaceAfter
        self.textAlign = textAlign
        self.listStyle = listStyle
        self.markerGap = markerGap
        self.hangingPunctuation = hangingPunctuation
        self.wordSpacingMin = wordSpacingMin
        self.wordSpacingDesired = wordSpacingDesired
        self.wordSpacingMax = wordSpacingMax
        self.lastLineAlign = lastLineAlign
        self.hyphenate = hyphenate
        self.hyphenateMinWord = hyphenateMinWord
        self.hyphenateMinBefore = hyphenateMinBefore
        self.hyphenateMinAfter = hyphenateMinAfter
        self.hyphenateBias = hyphenateBias
        self.hyphenateCapitalized = hyphenateCapitalized
        self.noBreak = noBreak
    }
}

/// Which letters of `start..<end` have No Break. Empty when none has.
private func noBreakLetters(_ ranges: [Range<Int>], _ start: Int, _ end: Int) -> [Bool] {
    var out: [Bool] = []
    for r in ranges {
        let (a, b) = (max(r.lowerBound, start), min(r.upperBound, end))
        guard a < b else { continue }
        if out.isEmpty { out = Array(repeating: false, count: end - start) }
        for i in a..<b { out[i - start] = true }
    }
    return out
}

/// Whether no line may end at the row of blanks `[a, b)`: it and the letter at
/// each side of it have No Break.
private func heldRow(_ noBreak: [Bool], _ chars: [Character], _ a: Int, _ b: Int) -> Bool {
    a > 0 && b < noBreak.count && noBreak[(a - 1)...b].allSatisfy { $0 }
        && chars[a - 1] != "\n" && chars[b] != "\n"
}

/// The end of the word that ends at `end`, with the words that held rows of
/// blanks tie to it: they are one word for the greedy lines.
private func heldWordEnd(_ noBreak: [Bool], _ chars: [Character], _ wordEnd: Int) -> Int {
    var end = wordEnd
    while !noBreak.isEmpty && end < chars.count {
        var next = end
        while next < chars.count && chars[next] != "\n" && isSpaceChar(chars[next]) { next += 1 }
        if next == end || !heldRow(noBreak, chars, end, next) { break }
        end = next
        while end < chars.count && chars[end] != "\n" && !isSpaceChar(chars[end]) { end += 1 }
    }
    return end
}

/// How wide the word `[start, end)` goes on from `at` without a place where a
/// line may end; nil where no line may begin, between two letters that both have
/// No Break.
private func heldWidth(_ noBreak: [Bool], _ widths: [Double], _ at: Int, _ start: Int, _ end: Int) -> Double? {
    if noBreak.isEmpty { return widths[at] }
    if at > start && noBreak[at - 1] && noBreak[at] { return nil }
    var (w, i) = (widths[at], at + 1)
    while i < end && noBreak[i - 1] && noBreak[i] { w += widths[i]; i += 1 }
    return w
}

/// True if `c` may hang into the *left* margin per PARAGRAPH.md
/// §Hanging Punctuation. Straight quotes hang either side; the
/// curly directional variants hang only on their matching side.
public func isLeftHanger(_ c: Character) -> Bool {
    switch c {
    case "\"", "'",                                     // straight quotes (both)
         "\u{201C}", "\u{2018}",                        // " ' (left curly)
         "\u{00AB}", "\u{2039}",                        // « ‹
         "(", "[", "{":
        return true
    default: return false
    }
}

/// True if `c` may hang into the *right* margin per PARAGRAPH.md
/// §Hanging Punctuation. Periods, commas, close quotes / brackets
/// always qualify when at end-of-line; dashes qualify only at
/// end-of-line (the layout consults this only on last visible
/// glyph so the EOL constraint is implicit).
public func isRightHanger(_ c: Character) -> Bool {
    switch c {
    case "\"", "'",                                     // straight quotes (both)
         "\u{201D}", "\u{2019}",                        // " ' (right curly)
         "\u{00BB}", "\u{203A}",                        // » ›
         ")", "]", "}",
         ".", ",",
         "-", "\u{2013}", "\u{2014}":                   // - – —
        return true
    default: return false
    }
}

/// Visible width of a line: max `right` of any non-trailing-space glyph.
private func trimmedLineWidth(_ line: LineInfo, _ glyphs: [TextGlyph]) -> Double {
    var w: Double = 0
    for g in glyphs[line.glyphStart..<line.glyphEnd] {
        if !g.isTrailingSpace && g.right > w { w = g.right }
    }
    return w
}

/// Paragraph-aware layout. For each segment lays out the covered
/// slice with the segment's effective wrap width
/// (`maxWidth - leftIndent - rightIndent`), inserts spaceBefore /
/// spaceAfter vertical gaps between paragraphs (the very first
/// paragraph's spaceBefore is always skipped per PARAGRAPH.md
/// §SVG attribute mapping), shifts the first line by
/// firstLineIndent, and applies the segment's horizontal alignment.
///
/// `paragraphs` must be ordered by `charStart`; gaps between
/// segments and content past the last segment fall back to a
/// default paragraph (left-aligned, no indents, no extra spacing).
/// When `paragraphs` is empty the entire content is treated as one
/// default paragraph — equivalent to calling `layoutText`.
///
/// Phase 5: alignment supports `.left` / `.center` / `.right`. The
/// four `JUSTIFY_*` modes fall back to `.left`.
public func layoutTextWithParagraphs(_ content: String,
                                     maxWidth: Double,
                                     fontSize: Double,
                                     paragraphs: [ParagraphSegment],
                                     measure: (String) -> Double,
                                     perCharWidths: [Double]? = nil) -> TextLayout {
    let chars = Array(content)
    let n = chars.count
    let lineHeight = fontSize
    let ascent = fontSize * 0.8

    // Build the effective segment list: gap-fill so every char is
    // covered exactly once.
    var segs: [ParagraphSegment] = []
    var cursor = 0
    for p in paragraphs {
        let start = max(p.charStart, cursor); let s = min(start, n)
        let end = min(max(p.charEnd, s), n)
        if s > cursor {
            segs.append(ParagraphSegment(charStart: cursor, charEnd: s))
        }
        if end > s {
            var seg = p
            seg.charStart = s; seg.charEnd = end
            segs.append(seg)
        }
        cursor = end
    }
    if cursor < n {
        segs.append(ParagraphSegment(charStart: cursor, charEnd: n))
    }
    if segs.isEmpty {
        var seg = paragraphs.first ?? ParagraphSegment()
        seg.charStart = 0; seg.charEnd = n
        segs.append(seg)
    }

    var allGlyphs: [TextGlyph] = []
    var allLines: [LineInfo] = []
    var yOffset: Double = 0

    for (pi, seg) in segs.enumerated() {
        if pi > 0 { yOffset += seg.spaceBefore }
        let slice = String(chars[seg.charStart..<seg.charEnd])
        // Phase 6: an active list adds markerGap to the effective
        // left indent (so the marker has room before the text) AND
        // suppresses firstLineIndent — the marker already occupies
        // the first-line position so a separate first-line offset
        // would push the text away from the marker.
        let hasList = seg.listStyle != nil
        let listIndent: Double = hasList ? seg.markerGap : 0
        let effectiveMax: Double = maxWidth > 0
            ? max(0, maxWidth - seg.leftIndent - listIndent - seg.rightIndent) : 0
        // Negative firstLineIndent (hanging indent) shifts the first
        // line LEFT of the left-indent edge — keep the sign so the
        // per-line offset can hang. `lineMax` inside the inner layout
        // only narrows when this is positive, so hanging indents do
        // not change the wrap decision. Mirrors python's
        // `first_line_extra` in layout_with_paragraphs.
        let firstLineExtra: Double = hasList ? 0 : seg.firstLineIndent
        // Phase 10: justify segments go through the every-line
        // composer instead of greedy first-fit. Falls back to greedy
        // when the composer can't find a feasible composition.
        let para: TextLayout
        // Slice the per-char widths to match this paragraph's content.
        let segWidths: [Double]? = perCharWidths.map {
            Array($0[seg.charStart..<seg.charEnd])
        }
        let noBreak = noBreakLetters(seg.noBreak, seg.charStart, seg.charEnd)
        if seg.textAlign == .justify && effectiveMax > 0 {
            // Justify dispatch is nested (not folded into one `if`)
            // so that a nil composer result falls back to PLAIN
            // layout — never to the hyphenating greedy path. Folding
            // the optional binding into the justify `if` would let a
            // nil result drop through to `else if seg.hyphenate` and
            // wrongly hyphenate a justify segment. Mirrors python's
            // nested justify-then-plain fallback in
            // layout_with_paragraphs.
            if let kp = justifyLayoutSegment(slice, maxWidth: effectiveMax,
                                              fontSize: fontSize, seg: seg,
                                              measure: measure,
                                              firstLineExtra: firstLineExtra,
                                              perCharWidths: segWidths,
                                              noBreak: noBreak) {
                para = kp
            } else {
                para = layoutText(slice, maxWidth: effectiveMax,
                                  fontSize: fontSize, measure: measure,
                                  perCharWidths: segWidths,
                                  firstLineExtra: firstLineExtra, noBreak: noBreak)
            }
        } else if seg.hyphenate && effectiveMax > 0 {
            // Plain (non-justify) layout supports hyphenation via a
            // greedy break-at-largest-fitting-prefix path. Without
            // this, seg.hyphenate had no effect on left-aligned text
            // because plain `layoutText` didn't consult patterns.
            let opts = HyphenOpts(minWord: seg.hyphenateMinWord,
                                  minBefore: seg.hyphenateMinBefore,
                                  minAfter: seg.hyphenateMinAfter,
                                  allowCapitalized: seg.hyphenateCapitalized)
            para = layoutTextWithHyphen(slice, maxWidth: effectiveMax,
                                        fontSize: fontSize, opts: opts,
                                        measure: measure,
                                        firstLineExtra: firstLineExtra,
                                        perCharWidths: segWidths, noBreak: noBreak)
        } else {
            para = layoutText(slice, maxWidth: effectiveMax,
                              fontSize: fontSize, measure: measure,
                              perCharWidths: segWidths,
                              firstLineExtra: firstLineExtra, noBreak: noBreak)
        }
        let firstLineNoInCombined = allLines.count
        let linesN = para.lines.count
        // A segment may span multiple sub-paragraphs (the user typed
        // "a\nb\nc" then applied panel attrs — one wrapper covers all
        // three). spaceBefore / spaceAfter are paragraph attributes,
        // so they must apply between each sub-paragraph too, not just
        // between top-level segments. Accumulates as we cross hard
        // breaks within the segment.
        var subParaDelta: Double = 0
        for (li, line) in para.lines.enumerated() {
            if li > 0 && para.lines[li - 1].hardBreak {
                subParaDelta += seg.spaceAfter + seg.spaceBefore
            }
            let xShift = seg.leftIndent + listIndent + (li == 0 ? firstLineExtra : 0)
            let lineAvail: Double = effectiveMax > 0
                ? max(0, effectiveMax - (li == 0 ? firstLineExtra : 0)) : 0
            let visibleW = trimmedLineWidth(line, para.glyphs)
            // Phase 7: hanging punctuation. Offset hangable chars
            // at line start / end outside the effective edge per
            // PARAGRAPH.md §Hanging Punctuation. Alignment per
            // spec: left-aligned hangs only left, right-aligned
            // only right, centered both.
            var leftHangW: Double = 0
            var rightHangW: Double = 0
            if seg.hangingPunctuation {
                // Justify is treated like Left/Center for left-edge
                // hangs. A stretched line has been made as much wider as
                // hangs at its two sides (`justifyLayoutSegment`), so moving
                // it to the left lets the right side hang too.
                let allowLeft = seg.textAlign == .left
                    || seg.textAlign == .center
                    || seg.textAlign == .justify
                let allowRight = seg.textAlign == .right || seg.textAlign == .center
                if allowLeft, let g = para.glyphs[line.glyphStart..<line.glyphEnd]
                       .first(where: { !$0.isTrailingSpace }) {
                    let c = chars[seg.charStart + g.idx]
                    if isLeftHanger(c) { leftHangW = g.right - g.x }
                }
                if allowRight, let g = para.glyphs[line.glyphStart..<line.glyphEnd]
                       .reversed().first(where: { !$0.isTrailingSpace }) {
                    let c = chars[seg.charStart + g.idx]
                    if isRightHanger(c) { rightHangW = g.right - g.x }
                }
            }
            let effectiveVisibleW = max(0, visibleW - leftHangW - rightHangW)
            // For a justified segment the body lines are stretched to
            // fill the line width by the composer, so a Justify-arm
            // shift of 0 leaves them flush with both edges. The LAST
            // line is *not* stretched (composer convention), so it
            // needs to be positioned per `seg.lastLineAlign` —
            // otherwise justify_right / justify_center / justify_left
            // all visually look like left-aligned.
            let isLastLineOfSegment = li + 1 == linesN
            let effectiveAlign: TextAlign =
                (seg.textAlign == .justify && isLastLineOfSegment)
                    ? seg.lastLineAlign
                    : seg.textAlign
            let alignShift: Double
            switch effectiveAlign {
            case .left, .justify: alignShift = -leftHangW
            case .center:
                alignShift = lineAvail > effectiveVisibleW
                    ? (lineAvail - effectiveVisibleW) / 2 - leftHangW
                    : -leftHangW
            case .right:
                alignShift = lineAvail > effectiveVisibleW
                    ? lineAvail - effectiveVisibleW : 0
            }
            let totalShift = xShift + alignShift
            let origStart = seg.charStart + line.start
            let origEnd = seg.charStart + line.end
            let baseline = yOffset + line.baselineY + subParaDelta
            let top = yOffset + line.top + subParaDelta
            let glyphStart = allGlyphs.count
            for g in para.glyphs[line.glyphStart..<line.glyphEnd] {
                allGlyphs.append(TextGlyph(
                    idx: seg.charStart + g.idx,
                    line: firstLineNoInCombined + li,
                    x: g.x + totalShift,
                    right: g.right + totalShift,
                    baselineY: g.baselineY + yOffset + subParaDelta,
                    top: g.top + yOffset + subParaDelta,
                    height: g.height,
                    isTrailingSpace: g.isTrailingSpace))
            }
            let glyphEnd = allGlyphs.count
            var info = LineInfo(start: origStart, end: origEnd,
                                hardBreak: line.hardBreak,
                                top: top, baselineY: baseline,
                                height: line.height,
                                width: visibleW + totalShift)
            info.glyphStart = glyphStart
            info.glyphEnd = glyphEnd
            info.trailingHyphen = line.trailingHyphen
            allLines.append(info)
        }
        if !para.lines.isEmpty {
            yOffset += Double(para.lines.count) * lineHeight + subParaDelta
        }
        yOffset += seg.spaceAfter
    }

    if allLines.isEmpty {
        // Empty content — keep the single-empty-line invariant.
        var info = LineInfo(start: 0, end: 0, hardBreak: false,
                            top: 0, baselineY: ascent, height: lineHeight, width: 0)
        info.glyphStart = 0; info.glyphEnd = 0
        allLines.append(info)
    }

    return TextLayout(glyphs: allGlyphs, lines: allLines,
                      fontSize: fontSize, charCount: n)
}

// MARK: - Phase 10: Justify path via Knuth-Plass composer

/// Map the dialog bias slider (0..6) to a KP penalty value.
/// 0 = Better Spacing (cheap hyphens), 6 = Fewer Hyphens (expensive).
/// Linear interpolation over [50, 1000].
private func hyphenPenaltyFromBias(_ bias: Int) -> Double {
    50 + Double(min(max(bias, 0), 6)) * (950.0 / 6.0)
}

/// Justify-mode line layout via the every-line composer. Returns nil
/// when no feasible composition exists (caller falls back to greedy
/// first-fit). Mirrors `justify_layout` in jas_dioxus.
///
/// The caller moves the first line by `firstLineExtra`. An indented one has so
/// much less room; a hanging one breaks as early as if it did not hang, and is
/// then stretched on to the right margin (PARAGRAPH.md, "The room of an
/// indented first line").
func justifyLayoutSegment(_ content: String, maxWidth: Double,
                          fontSize: Double, seg: ParagraphSegment,
                          measure: (String) -> Double,
                          firstLineExtra: Double = 0.0,
                          perCharWidths: [Double]? = nil,
                          noBreak: [Bool] = []) -> TextLayout? {
    let lineHeight = fontSize
    let ascent = fontSize * 0.8
    let chars = Array(content)
    let n = chars.count
    if n == 0 {
        var info = LineInfo(start: 0, end: 0, hardBreak: false,
                            top: 0, baselineY: ascent,
                            height: lineHeight, width: 0)
        info.glyphStart = 0; info.glyphEnd = 0
        return TextLayout(glyphs: [], lines: [info],
                          fontSize: fontSize, charCount: 0)
    }

    // Each letter in its own tspan's face; the glue and the synthetic hyphen are
    // the element's.
    let widths = perCharWidths.flatMap { $0.count == n ? $0 : nil } ?? letterWidths(content, measure)
    func span(_ a: Int, _ b: Int) -> Double { widths[a..<b].reduce(0, +) }
    let spaceW = measure(" ")
    let desiredW = spaceW * seg.wordSpacingDesired / 100
    let stretchW = spaceW * (seg.wordSpacingMax - seg.wordSpacingDesired) / 100
    let shrinkW = spaceW * (seg.wordSpacingDesired - seg.wordSpacingMin) / 100
    let hyphenW = measure("-")
    let hyphenPen = hyphenPenaltyFromBias(seg.hyphenateBias)

    // Sub-paragraphs split on '\n'.
    var paraStarts: [Int] = [0]
    for (i, c) in chars.enumerated() where c == "\n" { paraStarts.append(i + 1) }
    paraStarts.append(n + 1)

    var allGlyphs: [TextGlyph] = []
    var allLines: [LineInfo] = []
    var nextLineNo = 0

    for k in 0..<(paraStarts.count - 1) {
        let paraStart = paraStarts[k]
        let paraEndExcl = min(max(0, paraStarts[k + 1] - 1), n)
        if paraStart > n { break }
        let sliceChars = Array(chars[paraStart..<paraEndExcl])

        var items: [KPItem] = []
        var i = 0
        while i < sliceChars.count {
            if sliceChars[i].isWhitespace {
                var j = i
                while j < sliceChars.count && sliceChars[j].isWhitespace { j += 1 }
                if heldRow(noBreak, chars, paraStart + i, paraStart + j) {
                    // A glue behind a penalty is no place for a break, nor is this penalty.
                    items.append(.penalty(width: 0, value: kpPenaltyInfinity, flagged: false,
                                          charIdx: paraStart + i))
                }
                items.append(.glue(width: desiredW, stretch: stretchW,
                                   shrink: shrinkW,
                                   charIdx: paraStart + i))
                i = j
                continue
            }
            let wordStart = i
            while i < sliceChars.count && !sliceChars[i].isWhitespace { i += 1 }
            let word = String(sliceChars[wordStart..<i])
            let wordW = span(paraStart + wordStart, paraStart + i)
            // Hyphenation candidates inside the word. Capitalized
            // words (proper nouns) are excluded unless explicitly
            // allowed — without this, "Trump" hyphenates to
            // "T-rump" via the sample pattern set.
            let startsCapital = word.first?.isUppercase ?? false
            let held = !noBreak.isEmpty && noBreak[(paraStart + wordStart)..<(paraStart + i)].contains(true)
            if seg.hyphenate && !held && word.count >= seg.hyphenateMinWord
                && (seg.hyphenateCapitalized || !startsCapital) {
                let breaks = hyphenate(word, patterns: enUsPatternsSample,
                                        minBefore: seg.hyphenateMinBefore,
                                        minAfter: seg.hyphenateMinAfter)
                var cur = 0
                for bi in 0..<breaks.count {
                    if !breaks[bi] || bi == 0 || bi >= breaks.count - 1 { continue }
                    let preW = span(paraStart + wordStart + cur, paraStart + wordStart + bi)
                    items.append(.box(width: preW,
                                       charIdx: paraStart + wordStart + cur))
                    items.append(.penalty(width: hyphenW, value: hyphenPen,
                                           flagged: true,
                                           charIdx: paraStart + wordStart + bi))
                    cur = bi
                }
                items.append(.box(width: span(paraStart + wordStart + cur, paraStart + i),
                                   charIdx: paraStart + wordStart + cur))
            } else {
                items.append(.box(width: wordW, charIdx: paraStart + wordStart))
            }
        }
        // End-of-paragraph terminator.
        items.append(.glue(width: 0, stretch: 1e9, shrink: 0,
                           charIdx: paraStart + sliceChars.count))
        items.append(.penalty(width: 0, value: -kpPenaltyInfinity,
                               flagged: false,
                               charIdx: paraStart + sliceChars.count))

        // Only the very first line of the very first sub-paragraph
        // carries the indent — subsequent sub-paragraphs (split on
        // '\n') start a fresh line at the normal left edge. Narrowing
        // line 0 makes the indented first line break earlier instead
        // of overflowing. Mirrors python's `line_widths` in
        // `_justify_layout_segment`. `kpCompose` reuses the last entry
        // for all later lines, so [narrowed, full] applies the narrow
        // width to line 0 and the full width to every line after.
        let lineWidths: [Double] = (k == 0 && firstLineExtra > 0.0)
            ? [max(0.0, maxWidth - firstLineExtra), maxWidth]
            : [maxWidth]
        // Try the strict cap first (Knuth's default 10 = "loose" but
        // typographically acceptable). If no feasible composition
        // exists at that cap, retry with a much looser cap so the
        // paragraph still justifies — falling all the way back to
        // ragged-left would be visually worse than a too-loose body
        // line. Mirrors professional illustration / page-layout
        // behavior: allow looser spacing rather than abandon justify
        // entirely.
        let breaksOrNil: [KPBreak]? =
            kpCompose(items: items, lineWidths: lineWidths)
                ?? kpCompose(items: items, lineWidths: lineWidths,
                              opts: KPOpts(maxRatio: 100))
        guard let breaks = breaksOrNil, !breaks.isEmpty else {
            return nil
        }

        var prevBreak: Int? = nil
        let lineCount = breaks.count
        for (lidx, br) in breaks.enumerated() {
            let isLast = lidx == lineCount - 1
            let from = prevBreak.map { $0 + 1 } ?? 0
            let to = br.itemIdx
            let isFirst = paraStart == 0 && lidx == 0
            let lineWidth = isFirst ? max(0, maxWidth - firstLineExtra) : maxWidth
            // A stretched line fills its room with what stands between its
            // hanging characters (TEXT_LAYOUT.md, "Hanging punctuation").
            let stretched = !isLast || seg.lastLineAlign == .justify
            var hyphen = 0.0
            if case .penalty(let pw, _, _, _) = items[to] { hyphen = pw }
            // Blanks at the end of a stretched last line are trailing spaces too:
            // the items from here on take no room.
            var wordsEnd = to
            if stretched, isLast {
                let box = (from..<to).last { if case .box = items[$0] { return true } else { return false } }
                wordsEnd = box.map { $0 + 1 } ?? from
            }
            var hung = 0.0
            let (first, end) = (items[from].charIdx, items[wordsEnd].charIdx)
            if seg.hangingPunctuation, stretched, first < end {
                if isLeftHanger(chars[first]) { hung += widths[first] }
                if hyphen == 0, isRightHanger(chars[end - 1]) { hung += widths[end - 1] }
            }
            var x: Double = 0
            let lineStartChar = items[from].charIdx
            var lineEndChar = items[from].charIdx
            let glyphStart = allGlyphs.count
            let top = Double(nextLineNo) * lineHeight
            let baselineY = top + ascent
            for ii in from...to {
                let item = items[ii]
                let isTrailing = ii == to
                switch item {
                case .box(_, let charIdx):
                    let chunkEnd = ii + 1 < items.count
                        ? items[ii + 1].charIdx : (n + paraStart)
                    var ci = charIdx
                    while ci < min(chunkEnd, paraStart + sliceChars.count) {
                        let cw = widths[ci]
                        allGlyphs.append(TextGlyph(
                            idx: ci, line: nextLineNo,
                            x: x, right: x + cw,
                            baselineY: baselineY, top: top,
                            height: lineHeight,
                            isTrailingSpace: false))
                        x += cw
                        lineEndChar = ci + 1
                        ci += 1
                    }
                case .glue(let gw, let gs, let gz, let charIdx):
                    let runEnd = ii + 1 < items.count
                        ? items[ii + 1].charIdx : (paraStart + sliceChars.count)
                    if ii >= wordsEnd {
                        var wi = charIdx
                        while wi < runEnd {
                            allGlyphs.append(TextGlyph(
                                idx: wi, line: nextLineNo,
                                x: x, right: x,
                                baselineY: baselineY, top: top,
                                height: lineHeight,
                                isTrailingSpace: true))
                            wi += 1
                        }
                        lineEndChar = runEnd
                    } else {
                        let r: Double
                        if !stretched {
                            r = 0
                        } else if isLast || (isFirst && firstLineExtra < 0) || hung > 0 {
                            r = lastLineJustifyRatio(items: items, from: from,
                                                      to: wordsEnd, lineWidth: lineWidth - hyphen + hung)
                        } else {
                            r = br.ratio
                        }
                        let adj = r >= 0 ? gw + r * gs : gw + r * gz
                        var wi = charIdx
                        var placedFirst = false
                        while wi < runEnd {
                            let cw = !placedFirst ? adj : 0
                            allGlyphs.append(TextGlyph(
                                idx: wi, line: nextLineNo,
                                x: x, right: x + cw,
                                baselineY: baselineY, top: top,
                                height: lineHeight,
                                isTrailingSpace: false))
                            if !placedFirst { x += cw; placedFirst = true }
                            wi += 1
                        }
                        lineEndChar = runEnd
                    }
                case .penalty(let pw, _, _, let charIdx):
                    if isTrailing && pw > 0 {
                        allGlyphs.append(TextGlyph(
                            idx: charIdx, line: nextLineNo,
                            x: x, right: x + pw,
                            baselineY: baselineY, top: top,
                            height: lineHeight,
                            isTrailingSpace: false))
                        x += pw
                    }
                }
            }
            let glyphEnd = allGlyphs.count
            let hardBreak = isLast && paraEndExcl < n && chars[paraEndExcl] == "\n"
            // The renderer needs to draw a visible hyphen at end of
            // line when the composer broke inside a word at a
            // hyphenation penalty. The penalty's `width` is the
            // hyphen advance (already baked into x), and `width > 0`
            // distinguishes a hyphen penalty from the terminator
            // penalty (zero width). Source content has no hyphen at
            // this position, so without the explicit signal the
            // renderer would draw "exam" instead of "exam-".
            let trailingHyphen: Bool = {
                if case .penalty(let pw, _, _, _) = items[to], pw > 0 { return true }
                return false
            }()
            var info = LineInfo(start: lineStartChar, end: lineEndChar,
                                hardBreak: hardBreak,
                                top: top, baselineY: baselineY,
                                height: lineHeight, width: x)
            info.glyphStart = glyphStart
            info.glyphEnd = glyphEnd
            info.trailingHyphen = trailingHyphen
            allLines.append(info)
            nextLineNo += 1
            prevBreak = to
            _ = lineStartChar  // suppress unused warning
        }
    }

    if allLines.isEmpty {
        var info = LineInfo(start: 0, end: 0, hardBreak: false,
                            top: 0, baselineY: ascent,
                            height: lineHeight, width: 0)
        info.glyphStart = 0; info.glyphEnd = 0
        allLines.append(info)
    }

    return TextLayout(glyphs: allGlyphs, lines: allLines,
                      fontSize: fontSize, charCount: n)
}

/// Custom ratio for the last line of a JUSTIFY_ALL paragraph.
/// Excludes the fil-glue terminator so regular inter-word glues
/// stretch / shrink to fill the line.
private func lastLineJustifyRatio(items: [KPItem], from: Int, to: Int,
                                   lineWidth: Double) -> Double {
    var nat: Double = 0
    var stretchTotal: Double = 0
    var shrinkTotal: Double = 0
    for ii in from..<to {  // exclude trailing item `to`
        switch items[ii] {
        case .box(let w, _): nat += w
        case .glue(let w, let s, let z, _):
            if s >= 1e8 { continue }  // fil-glue terminator, ignore
            nat += w
            stretchTotal += s
            shrinkTotal += z
        case .penalty: break
        }
    }
    let slack = lineWidth - nat
    if slack > 0 && stretchTotal > 0 { return slack / stretchTotal }
    if slack < 0 && shrinkTotal > 0 { return slack / shrinkTotal }
    return 0
}
