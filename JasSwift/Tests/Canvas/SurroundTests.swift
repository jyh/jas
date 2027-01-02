import AppKit
import Testing
@testable import JasLib

/// CANVAS.md, *What is painted, from the bottom up*: what lies around the artboards
/// is the theme's `pane_bg`. It was one medium gray under every theme.
@MainActor
@Test func theSurroundIsTheThemesPaneColour() throws {
    for (theme, hex) in [("dark_gray", "#3c3c3c"), ("medium_gray", "#565656"), ("light_gray", "#f0f0f0")] {
        let model = Model()
        (model.viewOffsetX, model.viewOffsetY) = (100, 100)
        let view = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 60, height: 60))
        view.controller = Controller(model: model)
        view.document = model.document
        if theme != "dark_gray" { view.surround = resolveAppearance(theme).paneBg }
        let map = try #require(NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 60, pixelsHigh: 60, bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: map)
        view.draw(view.bounds)
        NSGraphicsContext.restoreGraphicsState()
        let got = try #require(map.colorAt(x: 30, y: 30)), want = NSColor(hex: hex)
        for (a, b) in [(got.redComponent, want.redComponent), (got.blueComponent, want.blueComponent)] {
            #expect(abs(a - b) < 0.02, "\(theme): \(got), wanted \(hex)")
        }
    }
}
