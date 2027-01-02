import Foundation

/// How a piece of a text is drawn where it says something of its own: at what size, how
/// far from its line's baseline, how wide and high, and how far apart its letters stand
/// (TEXT.md). Mirrors Rust `text_runs::run_face`, `run_dy`, `run_scale`, `run_spacing`.

/// What a piece's own `jasScript` makes of its size, and how far down it stands, in
/// parts of that size: as the same word does for a whole text.
private func script(_ t: Tspan) -> (size: Double, down: Double)? {
    switch t.jasScript {
    case "super": return (0.7, -0.35)
    case "sub": return (0.7, 0.2)
    case "none": return (1, 0)
    default: return nil
    }
}

/// The size a piece is drawn at. `text` is the text's own size and `drawn` the one it is
/// drawn at, which a raised text makes smaller: that holds for a piece without a size or
/// a script of its own.
func pieceSize(_ t: Tspan, text: Double, drawn: Double? = nil) -> Double {
    if let (k, _) = script(t) { return (t.fontSize ?? text) * k }
    return t.fontSize ?? drawn ?? text
}

/// How far below its line's baseline a piece stands. `lineDown` is how far the text's own
/// shift moved the line: a script of the piece's own undoes that.
func pieceDown(_ t: Tspan, text: Double, lineDown: Double) -> Double {
    (script(t).map { $0.down * (t.fontSize ?? text) - lineDown } ?? 0) - (t.baselineShift ?? 0)
}

/// A piece's own scales as factors; 1 where it has none, or no number above 0.
func ownScale(_ t: Tspan) -> (h: Double, v: Double) {
    func read(_ n: Double?) -> Double { n.map { $0.isFinite && $0 > 0 ? $0 / 100 : 1 } ?? 1 }
    return (read(t.horizontalScale), read(t.verticalScale))
}

/// A piece's share of the scales: its own take the place of the text's, which the whole
/// drawing has.
func pieceScale(_ v: Text, _ t: Tspan) -> (h: Double, v: Double) {
    let own = ownScale(t), text = letterScale(v)
    return (t.horizontalScale == nil ? 1 : own.h / text.h, t.verticalScale == nil ? 1 : own.v / text.v)
}

/// What stands after each letter of a piece drawn at `size`: its own tracking and
/// kerning, each in the place of the text's, which are `tracking` and `kerning` in px.
func pieceSpacing(_ t: Tspan, size: Double, tracking: Double, kerning: Double) -> Double {
    (t.letterSpacing.map { $0 * size } ?? tracking) + (t.jasKerningMode.map { letterSpacingPx("", $0, fontSize: size) } ?? kerning)
}

/// Whether a piece has a script, scales or a spacing of its own: a line with one is
/// drawn piece by piece, each where the layout has it.
func standsAlone(_ t: Tspan) -> Bool {
    t.jasScript != nil || t.horizontalScale != nil || t.verticalScale != nil || t.letterSpacing != nil || t.jasKerningMode != nil
}
