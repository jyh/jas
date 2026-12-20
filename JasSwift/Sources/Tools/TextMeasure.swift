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
    let font = resolveFont(family: family, bold: weight == "bold",
                           italic: style == "italic" || style == "oblique",
                           size: size)
    let attrs: [NSAttributedString.Key: Any] = ligatures ? [.font: font] : [.font: font, .ligature: 0]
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

/// Resolve a CSS `font-family` to an NSFont (``baseFace(_:size:)``), applying
/// bold / italic symbolic traits. `sans-serif`, and a family this machine does
/// not have, is the system font, whose descriptor resolves the traits to
/// actual bold / italic SF variants.
public func resolveFont(family: String, bold: Bool, italic: Bool,
                        size: Double) -> NSFont {
    // One lookup at a time (``withFontLookup``, STATUS-jas row 140).
    withFontLookup { resolveFontUnlocked(family: family, bold: bold, italic: italic, size: size) }
}

private func resolveFontUnlocked(family: String, bold: Bool, italic: Bool,
                                 size: Double) -> NSFont {
    var traits: NSFontDescriptor.SymbolicTraits = []
    if bold { traits.insert(.bold) }
    if italic { traits.insert(.italic) }
    let base = baseFace(family, size: CGFloat(size))
    return faceWithTraits(base, traits, size: CGFloat(size))
}

/// Deterministic stub measurer used by host-side tests.
public func stubMeasurer(_ size: Double) -> (String) -> Double {
    { s in Double(s.count) * size * 0.55 }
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
/// shift, passes none. `spacing` is the uniform `.kern` advance the canvas
/// draws every character with (tracking plus numeric kerning, in px), so a
/// tracked line wraps and aligns at the width it is drawn at. `cased: false`
/// takes the words as they are in the document.
/// Two neighbouring ranges of one face are set as one line by this platform, so
/// they are measured as one.
public func textPerCharWidths(_ tspans: [Tspan], element: Text, sizeScale: Double = 1.0, cased: Bool = true, spacing: Double = 0.0) -> [Double] {
    var runs: [(face: RangeFace, text: String)] = []
    for t in tspans where !t.content.isEmpty {
        let face = RangeFace(t, family: element.fontFamily, size: element.fontSize * sizeScale, weight: element.fontWeight, style: element.fontStyle)
        let shown = cased ? applyTextTransform(t.textTransform ?? element.textTransform, t.fontVariant ?? element.fontVariant, t.content) : t.content
        if let last = runs.last, last.face == face { runs[runs.count - 1].text += shown } else { runs.append((face, shown)) }
    }
    return runs.flatMap { letterWidths($0.text, $0.face.measurer(ligatures: spacing == 0)) }.map { $0 + spacing }
}

/// How far on each letter of a type on a path stands from the one before it, as the
/// canvas draws them. Mirrors Rust `path_letter_widths`.
public func textPerCharWidths(_ tspans: [Tspan], element: TextPath) -> [Double] {
    let spacing = letterSpacingPx(element.letterSpacing, element.kerning, fontSize: element.fontSize)
    return tspans.flatMap { t in
        letterWidths(applyTextTransform(t.textTransform ?? element.textTransform, t.fontVariant ?? element.fontVariant, t.content),
                     RangeFace(t, family: element.fontFamily, size: element.fontSize, weight: element.fontWeight, style: element.fontStyle).measurer())
    }.map { $0 + spacing }
}

/// The face a range is drawn in: its own, over its element's.
struct RangeFace: Equatable {
    let family: String, size: Double, bold: Bool, italic: Bool

    init(_ t: Tspan, family: String, size: Double, weight: String, style: String) {
        self.family = t.fontFamily ?? family
        self.size = t.fontSize ?? size
        bold = (t.fontWeight ?? weight) == "bold"
        italic = ["italic", "oblique"].contains(t.fontStyle ?? style)
    }

    var font: NSFont { resolveFont(family: family, bold: bold, italic: italic, size: size) }

    func measurer(ligatures: Bool = true) -> (String) -> Double {
        makeMeasurer(family: family, weight: bold ? "bold" : "normal", style: italic ? "italic" : "normal", size: size, ligatures: ligatures)
    }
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
