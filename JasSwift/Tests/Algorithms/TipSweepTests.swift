import Testing
@testable import JasLib

/// The same as in jas_dioxus/src/algorithms/tip_sweep_tests.rs. What the sweep
/// gives is held by the gestures that both apps read.
@Test func aLineOrATipOutOfReachCoversNothingAndSaysSoAtOnce() {
    func curve(_ l: Double) -> [OutlineSide] { [.curve((0, 0), (0, l), (l, l), (l, 0))] }
    func tip(_ r: Double) -> BrushTip { BrushTip(rx: r, ry: r, turned: 0) }
    #expect(sweptArea(curve(1e15), tip(5)).isEmpty)
    #expect(sweptArea(curve(1e200), tip(5)).isEmpty)
    #expect(sweptArea(curve(100), tip(1e15)).isEmpty)
    // So flat that the line is out of reach where the tip is a circle.
    #expect(sweptArea(curve(5e5), BrushTip(rx: 5e5, ry: 0.005, turned: 0)).isEmpty)
    #expect(!sweptArea(curve(9e5), tip(5)).isEmpty)
    #expect(!sweptArea(curve(1e5), BrushTip(rx: 5, ry: 0.05, turned: 0)).isEmpty)
}
