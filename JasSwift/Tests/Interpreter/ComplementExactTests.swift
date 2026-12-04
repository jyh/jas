import Testing
@testable import JasLib

// Row 401 (G8's Swift half): `complement` keeps S and B exactly. The spec says the
// result is ((H + 180) mod 360, S, B) (actions.yaml `complement_active_color`;
// SCHEMA.md's `complement` row). Rounding H, S and B to whole numbers before
// converting back lost a step: complement(#c86432) came back #3295c7, its brightest
// channel 199 where the input's is 200. The exact form maps each channel to
// max + min - c: it keeps max and min (so S and B), turns the hue by 180 degrees,
// and returns a gray (max == min) unchanged.

private func hex(_ r: Int, _ g: Int, _ b: Int) -> String {
    String(format: "#%02x%02x%02x", r, g, b)
}

private func channels(_ v: Value) -> (Int, Int, Int)? {
    guard case .color(let s) = v else { return nil }
    let (r, g, b) = parseHex(s)
    return (Int(r), Int(g), Int(b))
}

@Test func complementKeepsTheBrightestChannelExactly() {
    #expect(evaluate("complement(#c86432)", context: [:]) == .color("#3296c8"))
}

@Test func complementOfAGrayIsTheGray() {
    #expect(evaluate("complement(#808080)", context: [:]) == .color("#808080"))
}

@Test func complementOfANearGrayTurnsIt() {
    // Its saturation rounded to 0 under the old form, so it came back unchanged.
    // (255, 254, 254): max + min = 509, so (254, 255, 255) = #feffff.
    #expect(evaluate("complement(#fffefe)", context: [:]) == .color("#feffff"))
}

@Test func complementKeepsMaxAndMinAndIsItsOwnInverseOnAGrid() {
    var checked = 0, bad: [String] = []
    for r in stride(from: 0, through: 255, by: 15) {
        for g in stride(from: 0, through: 255, by: 15) {
            for b in stride(from: 0, through: 255, by: 15) {
                let c = hex(r, g, b)
                guard let (cr, cg, cb) = channels(evaluate("complement(\(c))", context: [:])) else {
                    bad.append("\(c): not a colour"); continue
                }
                let back = evaluate("complement(\(hex(cr, cg, cb)))", context: [:])
                let keeps = max(cr, cg, cb) == max(r, g, b) && min(cr, cg, cb) == min(r, g, b)
                let sum = (cr + r == max(r, g, b) + min(r, g, b)) && (cg + g == max(r, g, b) + min(r, g, b))
                    && (cb + b == max(r, g, b) + min(r, g, b))
                if !(keeps && sum && back == .color(c)) { bad.append(c) }
                checked += 1
            }
        }
    }
    #expect(checked == 5832, "the grid is 18^3 colours")
    #expect(bad.isEmpty, "\(bad.count) of \(checked) colours break max + min - c; first: \(bad.prefix(5))")
}
