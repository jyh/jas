import AppKit
import Foundation

// MARK: - Text width measurement
//
// Returns a closure that measures the rendered width of a string in
// points for a given font. In-process tests run without a real font
// (or want deterministic behavior) and use the stub measurer; the live
// app uses NSFont + NSAttributedString sizing.

///
/// Without `ligatures` each letter is a sign of its own, as in a tracked line: the
/// spacing goes after every letter.
public func makeMeasurer(family: String, weight: String, style: String, size: Double, ligatures: Bool = true) -> (String) -> Double {
    let font = resolveFont(family: family, weight: weight,
                           italic: style == "italic" || style == "oblique",
                           size: size)
    let attrs: [NSAttributedString.Key: Any] = ligatures
        ? [.font: font, .paragraphStyle: ltrParagraphStyle]
        : [.font: font, .ligature: 0, .paragraphStyle: ltrParagraphStyle]
    return { s in
        if s.isEmpty { return 0.0 }
        // The measure holds the font lock too (row 178): measured concurrently
        // outside it, an italic job read the regular face's width (1 run in 20
        // of `makeMeasurerIsSafeUnderConcurrency`, 11-19).
        return withFontLookup {
            Double(NSAttributedString(string: s, attributes: attrs).size().width)
        }
    }
}

/// Resolve a CSS `font-family`, a weight as the document says it (`bold`, `700`) and a
/// slant to an NSFont (``faceOf(_:weight:italic:size:)``). `sans-serif`, and a family
/// this machine does not have, is the system font.
public func resolveFont(family: String, weight: String, italic: Bool, size: Double) -> NSFont {
    resolveFace(family: family, weight: weight, italic: italic, size: size).font
}

/// The same with what its letters are drawn with.
public func resolveFace(family: String, weight: String, italic: Bool, size: Double) -> DrawnFace {
    // One lookup at a time (``withFontLookup``, STATUS-jas row 140).
    withFontLookup { faceOf(family, weight: cssWeight(weight), italic: italic, size: CGFloat(size)) }
}

/// Deterministic stub measurer used by host-side tests.
public func stubMeasurer(_ size: Double) -> (String) -> Double {
    { s in Double(s.count) * size * 0.55 }
}

/// Bucket per-range widths into one advance per WHOLE-TEXT `Character` (row 719),
/// with the spacing after it, so a cluster split across a style boundary
/// (e.g. `"xe"` + bold `"\u{0301}a"`) combines into the owning letter's single
/// slot instead of shifting every later glyph's width by one.
private func bucketRangeWidths(
    _ texts: [String],
    widths: [[Double]],
    spacings: [Double],
    measurers: [((String) -> Double)]
) -> [(width: Double, after: Double)] {
    let whole = texts.joined()
    let owners = wholeLetterOwners(whole)
    var out = Array(repeating: 0.0, count: whole.count)
    var scalarPos = 0
    for (text, ws) in zip(texts, widths) {
        for (ch, w) in zip(text, ws) {
            if scalarPos < owners.count {
                out[owners[scalarPos]] += w
            }
            scalarPos += ch.unicodeScalars.count
        }
    }
    // Whole-text letter spacing less interior ends of face-joined virama pieces
    // (row 719 + row 710): one shared helper `shapedSpacingAfterRuns`.
    let sp = shapedSpacingAfterRuns(texts, measurers, spacings: spacings)
    return Array(zip(out, sp))
}

/// Compute one width per visible character, walking the element's
/// tspans and falling back to element-level defaults for any
/// override slot that's `nil`. Output length matches
/// `applyTextTransform(elementTextTransform, elementFontVariant,
/// elementContent).count` when each tspan has the same effective
/// transform as the element; mismatched per-tspan transforms can
/// still produce the right count for ASCII (uppercased() preserves
/// length there), and the layout falls back to its own measure when
/// the array is the wrong size.
///
/// `sizeScale` is a baseline shift's scale (0.7 for super and sub): the
/// canvas draws a run with no size of its own at the element's SCALED size,
/// so its widths are taken there too (a tspan's own size is not scaled), as
/// Rust's shared plan takes them. The Type tool, which lays out with no
/// shift, passes none. `spacing` and `kerning` are the text's tracking and its
/// numeric kerning in px, the `.kern` the canvas draws the letters with where a
/// range has none of its own, so a tracked line wraps and aligns at the width it
/// is drawn at; a range's own scale is in its widths too. `cased: false`
/// takes the words as they are in the document.
/// Two neighbouring ranges of one face are set as one line by this platform, so
/// they are measured as one.
public func textPerCharWidths(_ tspans: [Tspan], element: Text, sizeScale: Double = 1.0, cased: Bool = true, spacing: Double = 0.0, kerning: Double = 0.0) -> [Double] {
    var runs: [(face: RangeFace, text: String, spacing: Double, scale: Double)] = []
    for t in tspans where !t.content.isEmpty {
        let face = RangeFace(t, of: element, sizeScale: sizeScale)
        let own = pieceSpacing(t, size: face.size, tracking: spacing, kerning: kerning), scale = pieceScale(element, t).h
        let shown = cased ? applyTextTransform(t.textTransform ?? element.textTransform, t.fontVariant ?? element.fontVariant, t.content) : t.content
        if let last = runs.last, last.face == face, last.spacing == own, last.scale == scale {
            runs[runs.count - 1].text += shown
        } else {
            runs.append((face, shown, own, scale))
        }
    }
    let texts = runs.map(\.text)
    let measurers = runs.map { $0.face.measurer(ligatures: $0.spacing == 0) }
    let raw = zip(runs, measurers).map { run, measure in letterWidths(run.text, measure).map { $0 * run.scale } }
    return bucketRangeWidths(texts, widths: raw, spacings: runs.map { $0.spacing * $0.scale }, measurers: measurers).map { $0.width + $0.after }
}

/// How wide each letter of a type on a path is, and the spacing after it, as the
/// canvas draws them. Mirrors Rust `path_letter_widths`.
public func pathLetterWidths(_ element: TextPath) -> [(width: Double, after: Double)] {
    let tspans = element.tspans
    let shown = tspans.map { applyTextTransform($0.textTransform ?? element.textTransform, $0.fontVariant ?? element.fontVariant, $0.content) }
    let measurers = tspans.map { RangeFace($0, family: element.fontFamily, size: element.fontSize, weight: element.fontWeight, style: element.fontStyle).measurer() }
    let spacings = pathSpacings(element)
    let raw = zip(shown, measurers).map { letterWidths($0, $1) }
    return bucketRangeWidths(shown, widths: raw, spacings: spacings, measurers: measurers)
}

/// What stands after each letter of every range of a type on a path.
func pathSpacings(_ element: TextPath) -> [Double] {
    let tracking = letterSpacingPx(element.letterSpacing, "", fontSize: element.fontSize)
    let kerning = letterSpacingPx("", element.kerning, fontSize: element.fontSize)
    return element.tspans.map { pieceSpacing($0, size: $0.fontSize ?? element.fontSize, tracking: tracking, kerning: kerning) }
}

/// The face a range is drawn in: its own, over its element's.
struct RangeFace: Equatable {
    let family: String, size: Double, weight: String, italic: Bool

    init(_ t: Tspan, family: String, size: Double, weight: String, style: String) {
        self.family = t.fontFamily ?? family
        self.size = t.fontSize ?? size
        self.weight = String(cssWeight(t.fontWeight ?? weight))
        italic = ["italic", "oblique"].contains(t.fontStyle ?? style)
    }

    /// The face of a range of a text that a baseline shift draws at `sizeScale` of its size.
    init(_ t: Tspan, of v: Text, sizeScale: Double = 1) {
        family = t.fontFamily ?? v.fontFamily
        size = pieceSize(t, text: v.fontSize, drawn: v.fontSize * sizeScale)
        weight = String(cssWeight(t.fontWeight ?? v.fontWeight))
        italic = ["italic", "oblique"].contains(t.fontStyle ?? v.fontStyle)
    }

    var drawn: DrawnFace { resolveFace(family: family, weight: weight, italic: italic, size: size) }

    func measurer(ligatures: Bool = true) -> (String) -> Double {
        makeMeasurer(family: family, weight: weight, style: italic ? "italic" : "normal", size: size, ligatures: ligatures)
    }
}

/// A text with a bold that is made, in a fill that is seen through: how much is seen of
/// it, and the same text in the whole of its colour. The system puts the inside of such
/// a letter down and then its edge, so the two are one thing only if they are faded as
/// one (``isDrawnApart``).
func madeBoldSeenThrough(_ elem: Element) -> (alpha: Double, solid: Element)? {
    let fill: Fill?, made: (Tspan) -> Bool, tspans: [Tspan]
    switch elem {
    case .text(let t):
        (fill, tspans) = (t.fill, t.tspans)
        made = { RangeFace($0, family: t.fontFamily, size: t.fontSize, weight: t.fontWeight, style: t.fontStyle).drawn.thicker }
    case .textPath(let t):
        (fill, tspans) = (t.fill, t.tspans)
        made = { RangeFace($0, family: t.fontFamily, size: t.fontSize, weight: t.fontWeight, style: t.fontStyle).drawn.thicker }
    default: return nil
    }
    guard let fill else { return nil }
    let alpha = fill.color.toRgba().3 * fill.opacity
    guard alpha < 1, tspans.contains(where: { !$0.content.isEmpty && made($0) }) else { return nil }
    return (alpha, withFill(elem, fill: Fill(color: fill.color.withAlpha(1), opacity: 1)))
}

/// Apply text-transform / font-variant: uppercase or lowercase
/// `content`. Small-caps renders as uppercase (placeholder shared
/// with Rust / OCaml). Public so the per-char width path can mirror
/// what the canvas renders.
public func applyTextTransform(_ tt: String, _ fv: String, _ content: String) -> String {
    if tt == "uppercase" || fv == "small-caps" { return content.uppercased() }
    if tt == "lowercase" { return content.lowercased() }
    return content
}

/// Where a place in the text (what `TextEditSession` edits) is among the letters
/// that are drawn (what `TextLayout` / `PathTextLayout` lays out), and back, under
/// each tspan's `textTransform` / `fontVariant` (row 625: `"ß"` is drawn `"SS"`).
/// The text is counted in Unicode scalars, as the session and the tspans count it;
/// the layout counts letters, and an accent typed apart is part of its letter
/// (row 636). Mirrors Rust `text_runs::CaseMap`.
public struct CaseMap {
    /// Of every letter, and of the end: where it starts in the text and in what is drawn.
    private let starts: [(source: Int, drawn: Int)]

    public init(text: Text) {
        self.init(tspans: text.tspans, textTransform: text.textTransform, fontVariant: text.fontVariant)
    }

    public init(textPath: TextPath) {
        self.init(tspans: textPath.tspans, textTransform: textPath.textTransform, fontVariant: textPath.fontVariant)
    }

    public init(tspans: [Tspan], textTransform: String, fontVariant: String) {
        // Row 719: map source scalar boundaries to WHOLE-TEXT drawn `Character`
        // boundaries (never per-tspan `Character` counts), so a letter split
        // across two tspans (e.g. `"xe"` + bold `"\u{0301}a"` or a cut flag)
        // stays one drawn letter and never shifts later indices.
        var wholeSource = ""
        var wholeDrawn = ""
        var drawnScalarAtSource: [Int] = []
        var drawnScalar = 0
        for t in tspans {
            let tt = t.textTransform ?? textTransform
            let fv = t.fontVariant ?? fontVariant
            wholeSource += t.content
            for sc in t.content.unicodeScalars {
                drawnScalarAtSource.append(drawnScalar)
                let transformed = applyTextTransform(tt, fv, String(sc))
                wholeDrawn += transformed
                drawnScalar += transformed.unicodeScalars.count
            }
        }
        drawnScalarAtSource.append(drawnScalar)

        let drawnStarts = wholeLetterScalarStarts(wholeDrawn)
        let totalDrawnLetters = drawnStarts.count - 1
        var map: [(source: Int, drawn: Int)] = []
        var srcScalar = 0
        var dli = 0
        for ch in wholeSource {
            let ds = drawnScalarAtSource[srcScalar]
            while dli < totalDrawnLetters && drawnStarts[dli] < ds {
                dli += 1
            }
            map.append((srcScalar, dli))
            srcScalar += ch.unicodeScalars.count
        }
        map.append((srcScalar, totalDrawnLetters))
        self.starts = map
    }

    /// The last letter that starts at or before `n`, by one of the two counts.
    private func last(_ count: KeyPath<(source: Int, drawn: Int), Int>, atOrBefore n: Int) -> Int {
        var lo = 0, hi = starts.count
        while lo < hi {
            let mid = (lo + hi) / 2
            if starts[mid][keyPath: count] <= n { lo = mid + 1 } else { hi = mid }
        }
        return max(0, lo - 1)
    }

    /// From inside a letter, its start.
    public func toDrawn(_ source: Int) -> Int { starts[last(\.source, atOrBefore: source)].drawn }

    /// From inside a letter that became two or three, the nearer end of it.
    public func toSource(_ drawn: Int) -> Int {
        let i = last(\.drawn, atOrBefore: drawn)
        guard i + 1 < starts.count else { return starts[i].source }
        let (a, b) = (starts[i], starts[i + 1])
        return drawn - a.drawn < b.drawn - drawn ? a.source : b.source
    }
}
