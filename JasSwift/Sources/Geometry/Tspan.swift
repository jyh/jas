import Foundation

/// Per-character-range formatting substructure for Text and TextPath.
///
/// Mirrors the Rust and Python Tspan types. See `TSPAN.md` at the
/// repository root for the language-agnostic design. All override
/// fields are `nil` to mean "inherit the parent element's effective
/// value"; explicit values override.
///
/// This is the minimal shape needed for canonical JSON parity with
/// Rust — the pure-function primitives (split, merge, split_range,
/// resolve_id) live in a later module when partial-tspan editing
/// lands on the Swift side.
/// Three-state per-range fill override on a `Tspan`:
/// - `nil` on `Tspan.fill` inherits the enclosing `Text`'s fill.
/// - `.noFill` suppresses fill (`fill="none"`).
/// - `.paint(Fill)` overrides with the given `Fill`.
public enum TspanFill: Equatable {
    case noFill
    case paint(Fill)
}

/// Three-state per-range stroke override on a `Tspan` (TSPAN.md):
/// - `nil` on `Tspan.stroke` inherits the enclosing `Text`'s stroke.
/// - `.noStroke` suppresses stroke (`stroke="none"`).
/// - `.paint(Stroke)` overrides with the given whole `Stroke`.
public enum TspanStroke: Equatable, Hashable {
    case noStroke
    case paint(Stroke)
}

public struct Tspan: Equatable {
    // Settable in this module, so that a changed copy is a copy with one thing
    // changed: a rebuild from the parts forgets the field that comes next.
    public internal(set) var id: UInt32
    public internal(set) var content: String
    public internal(set) var baselineShift: Double?
    public internal(set) var dx: Double?
    public internal(set) var fill: TspanFill?
    public internal(set) var stroke: TspanStroke?
    public internal(set) var fontFamily: String?
    public internal(set) var fontSize: Double?
    public internal(set) var fontStyle: String?
    public internal(set) var fontVariant: String?
    public internal(set) var fontWeight: String?
    public internal(set) var jasAaMode: String?
    public internal(set) var jasFractionalWidths: Bool?
    public internal(set) var jasKerningMode: String?
    public internal(set) var jasNoBreak: Bool?
    /// `super`, `sub` or `none`: where the piece stands and at what size, whatever
    /// the text's `baselineShift` says (TEXT.md).
    public internal(set) var jasScript: String?
    /// The piece's own scales in percent, in the place of the text's.
    public internal(set) var horizontalScale: Double?
    public internal(set) var verticalScale: Double?
    /// Marks a tspan as a paragraph wrapper when set to `"paragraph"`.
    /// Wrapper tspans implicitly group subsequent content tspans (until
    /// the next wrapper) into one paragraph for the Paragraph panel.
    public internal(set) var jasRole: String?
    // ── Paragraph attributes (Phase 3b panel-surface subset) ────
    // Per PARAGRAPH.md §SVG attribute mapping these live on the
    // paragraph wrapper tspan (jasRole == "paragraph"). Phase 3b
    // adds the five panel-surface attrs that the Paragraph panel
    // reads when populating its controls; the dialog attrs and the
    // remaining panel-surface space-before / space-after /
    // first-line-indent (CSS text-indent) land later.
    /// `jas:left-indent` — pt, unsigned. Effective on paragraph wrappers.
    public internal(set) var jasLeftIndent: Double?
    /// `jas:right-indent` — pt, unsigned. Effective on paragraph wrappers.
    public internal(set) var jasRightIndent: Double?
    /// `jas:hyphenate` — boolean master switch on the paragraph wrapper.
    public internal(set) var jasHyphenate: Bool?
    /// `jas:hanging-punctuation` — boolean on the paragraph wrapper.
    public internal(set) var jasHangingPunctuation: Bool?
    /// `jas:list-style` — single backing attr for both BULLETS_DROPDOWN
    /// and NUMBERED_LIST_DROPDOWN. Values: bullet-disc / bullet-open-circle
    /// / bullet-square / bullet-open-square / bullet-dash / bullet-check
    /// / num-decimal / num-lower-alpha / num-upper-alpha / num-lower-roman
    /// / num-upper-roman; absent = no marker.
    public internal(set) var jasListStyle: String?
    // ── Phase 1b1: remaining panel-surface paragraph attrs ──────
    /// CSS `text-align` on the paragraph wrapper tspan.
    public internal(set) var textAlign: String?
    /// CSS `text-align-last` on the paragraph wrapper tspan.
    public internal(set) var textAlignLast: String?
    /// CSS `text-indent` — pt, signed (negative = hanging indent).
    public internal(set) var textIndent: Double?
    /// `jas:space-before` — pt, unsigned.
    public internal(set) var jasSpaceBefore: Double?
    /// `jas:space-after` — pt, unsigned.
    public internal(set) var jasSpaceAfter: Double?
    // ── Phase 1b2 / 8: Justification dialog attrs ────────────
    public internal(set) var jasWordSpacingMin: Double?
    public internal(set) var jasWordSpacingDesired: Double?
    public internal(set) var jasWordSpacingMax: Double?
    public internal(set) var jasLetterSpacingMin: Double?
    public internal(set) var jasLetterSpacingDesired: Double?
    public internal(set) var jasLetterSpacingMax: Double?
    public internal(set) var jasGlyphScalingMin: Double?
    public internal(set) var jasGlyphScalingDesired: Double?
    public internal(set) var jasGlyphScalingMax: Double?
    public internal(set) var jasAutoLeading: Double?
    public internal(set) var jasSingleWordJustify: String?
    // ── Phase 1b3 / 9: Hyphenation dialog attrs ──────────────
    public internal(set) var jasHyphenateMinWord: Double?
    public internal(set) var jasHyphenateMinBefore: Double?
    public internal(set) var jasHyphenateMinAfter: Double?
    public internal(set) var jasHyphenateLimit: Double?
    public internal(set) var jasHyphenateZone: Double?
    public internal(set) var jasHyphenateBias: Double?
    public internal(set) var jasHyphenateCapitalized: Bool?
    public internal(set) var letterSpacing: Double?
    public internal(set) var lineHeight: Double?
    public internal(set) var rotate: Double?
    public internal(set) var styleName: String?
    /// Sorted-set of decoration members (`"underline"`, `"line-through"`).
    /// `nil` inherits the parent; `[]` is an explicit no-decoration
    /// override; writers sort members alphabetically.
    public internal(set) var textDecoration: [String]?
    public internal(set) var textRendering: String?
    public internal(set) var textTransform: String?
    public internal(set) var transform: Transform?
    public internal(set) var xmlLang: String?

    public init(id: UInt32 = 0, content: String = "",
                baselineShift: Double? = nil, dx: Double? = nil,
                fill: TspanFill? = nil,
                stroke: TspanStroke? = nil,
                fontFamily: String? = nil, fontSize: Double? = nil,
                fontStyle: String? = nil, fontVariant: String? = nil,
                fontWeight: String? = nil,
                jasAaMode: String? = nil, jasFractionalWidths: Bool? = nil,
                jasKerningMode: String? = nil, jasNoBreak: Bool? = nil,
                jasScript: String? = nil, horizontalScale: Double? = nil, verticalScale: Double? = nil,
                jasRole: String? = nil,
                jasLeftIndent: Double? = nil, jasRightIndent: Double? = nil,
                jasHyphenate: Bool? = nil, jasHangingPunctuation: Bool? = nil,
                jasListStyle: String? = nil,
                textAlign: String? = nil, textAlignLast: String? = nil,
                textIndent: Double? = nil,
                jasSpaceBefore: Double? = nil, jasSpaceAfter: Double? = nil,
                jasWordSpacingMin: Double? = nil,
                jasWordSpacingDesired: Double? = nil,
                jasWordSpacingMax: Double? = nil,
                jasLetterSpacingMin: Double? = nil,
                jasLetterSpacingDesired: Double? = nil,
                jasLetterSpacingMax: Double? = nil,
                jasGlyphScalingMin: Double? = nil,
                jasGlyphScalingDesired: Double? = nil,
                jasGlyphScalingMax: Double? = nil,
                jasAutoLeading: Double? = nil,
                jasSingleWordJustify: String? = nil,
                jasHyphenateMinWord: Double? = nil,
                jasHyphenateMinBefore: Double? = nil,
                jasHyphenateMinAfter: Double? = nil,
                jasHyphenateLimit: Double? = nil,
                jasHyphenateZone: Double? = nil,
                jasHyphenateBias: Double? = nil,
                jasHyphenateCapitalized: Bool? = nil,
                letterSpacing: Double? = nil, lineHeight: Double? = nil,
                rotate: Double? = nil, styleName: String? = nil,
                textDecoration: [String]? = nil, textRendering: String? = nil,
                textTransform: String? = nil, transform: Transform? = nil,
                xmlLang: String? = nil) {
        self.id = id; self.content = content
        self.baselineShift = baselineShift; self.dx = dx
        self.fill = fill; self.stroke = stroke
        self.fontFamily = fontFamily; self.fontSize = fontSize
        self.fontStyle = fontStyle; self.fontVariant = fontVariant
        self.fontWeight = fontWeight
        self.jasAaMode = jasAaMode; self.jasFractionalWidths = jasFractionalWidths
        self.jasKerningMode = jasKerningMode; self.jasNoBreak = jasNoBreak
        self.jasScript = jasScript; self.horizontalScale = horizontalScale; self.verticalScale = verticalScale
        self.jasRole = jasRole
        self.jasLeftIndent = jasLeftIndent
        self.jasRightIndent = jasRightIndent
        self.jasHyphenate = jasHyphenate
        self.jasHangingPunctuation = jasHangingPunctuation
        self.jasListStyle = jasListStyle
        self.textAlign = textAlign
        self.textAlignLast = textAlignLast
        self.textIndent = textIndent
        self.jasSpaceBefore = jasSpaceBefore
        self.jasSpaceAfter = jasSpaceAfter
        self.jasWordSpacingMin = jasWordSpacingMin
        self.jasWordSpacingDesired = jasWordSpacingDesired
        self.jasWordSpacingMax = jasWordSpacingMax
        self.jasLetterSpacingMin = jasLetterSpacingMin
        self.jasLetterSpacingDesired = jasLetterSpacingDesired
        self.jasLetterSpacingMax = jasLetterSpacingMax
        self.jasGlyphScalingMin = jasGlyphScalingMin
        self.jasGlyphScalingDesired = jasGlyphScalingDesired
        self.jasGlyphScalingMax = jasGlyphScalingMax
        self.jasAutoLeading = jasAutoLeading
        self.jasSingleWordJustify = jasSingleWordJustify
        self.jasHyphenateMinWord = jasHyphenateMinWord
        self.jasHyphenateMinBefore = jasHyphenateMinBefore
        self.jasHyphenateMinAfter = jasHyphenateMinAfter
        self.jasHyphenateLimit = jasHyphenateLimit
        self.jasHyphenateZone = jasHyphenateZone
        self.jasHyphenateBias = jasHyphenateBias
        self.jasHyphenateCapitalized = jasHyphenateCapitalized
        self.letterSpacing = letterSpacing; self.lineHeight = lineHeight
        self.rotate = rotate; self.styleName = styleName
        self.textDecoration = textDecoration; self.textRendering = textRendering
        self.textTransform = textTransform; self.transform = transform
        self.xmlLang = xmlLang
    }

    /// Default tspan: empty content, id 0, every override nil.
    public static func defaultTspan() -> Tspan { Tspan() }

    /// Resolve this tspan's effective fill against the enclosing element's
    /// fill: inherit when `self.fill` is `nil`, suppress on `.none`, or use
    /// the tspan's own `Fill`.
    public func effectiveFill(_ parent: Fill?) -> Fill? {
        switch fill {
        case nil: return parent
        case .some(.noFill): return nil
        case .some(.paint(let f)): return f
        }
    }

    /// Resolve this tspan's effective stroke against the enclosing element's
    /// stroke: inherit when `self.stroke` is `nil`, suppress on `.noStroke`,
    /// or use the tspan's own `Stroke`.
    public func effectiveStroke(_ parent: Stroke?) -> Stroke? {
        switch stroke {
        case nil: return parent
        case .some(.noStroke): return nil
        case .some(.paint(let s)): return s
        }
    }

    /// True if every override field is nil. A tspan with no
    /// overrides is purely content — it inherits everything from
    /// its parent element.
    public var hasNoOverrides: Bool {
        baselineShift == nil && dx == nil && fill == nil && stroke == nil
            && fontFamily == nil && fontSize == nil
            && fontStyle == nil && fontVariant == nil && fontWeight == nil
            && jasAaMode == nil && jasFractionalWidths == nil
            && jasKerningMode == nil && jasNoBreak == nil
            && jasScript == nil && horizontalScale == nil && verticalScale == nil
            && jasRole == nil
            && jasLeftIndent == nil && jasRightIndent == nil
            && jasHyphenate == nil && jasHangingPunctuation == nil
            && jasListStyle == nil
            && textAlign == nil && textAlignLast == nil
            && textIndent == nil
            && jasSpaceBefore == nil && jasSpaceAfter == nil
            && jasWordSpacingMin == nil && jasWordSpacingDesired == nil
            && jasWordSpacingMax == nil
            && jasLetterSpacingMin == nil && jasLetterSpacingDesired == nil
            && jasLetterSpacingMax == nil
            && jasGlyphScalingMin == nil && jasGlyphScalingDesired == nil
            && jasGlyphScalingMax == nil
            && jasAutoLeading == nil && jasSingleWordJustify == nil
            && jasHyphenateMinWord == nil && jasHyphenateMinBefore == nil
            && jasHyphenateMinAfter == nil && jasHyphenateLimit == nil
            && jasHyphenateZone == nil && jasHyphenateBias == nil
            && jasHyphenateCapitalized == nil
            && letterSpacing == nil && lineHeight == nil
            && rotate == nil && styleName == nil
            && textDecoration == nil && textRendering == nil
            && textTransform == nil && transform == nil && xmlLang == nil
    }
}

/// Returns the concatenation of every tspan's content in reading order.
/// This is the derived `Text.content` / `TextPath.content` value.
public func concatTspanContent(_ tspans: [Tspan]) -> String {
    tspans.reduce(into: "") { $0 += $1.content }
}
