import SwiftUI

/// What a Brushes-panel tile draws (BRUSHES.md §Panel body): its brush on one
/// short demo stroke, by the canvas's own brush algorithms. The law is
/// `test_fixtures/brush_preview/previews.json`, generated from the reference;
/// Rust's `brush_preview::preview` draws the same cases.
struct BrushPreview: Equatable {
    /// Filled, in the text's colour.
    var polygons: [[[Double]]] = []
    /// Stroked at `lineWidth` and `opacity`: a bristle brush's lines.
    var lines: [[[Double]]] = []
    var lineWidth = 0.0
    var opacity = 0.0

    /// The coordinate box: the small tile, 48 x 16, less its 1 point border, so
    /// that a small tile shows a nib at its true size.
    static let box = CGSize(width: 46, height: 14)

    static let demo: [PathCommand] = [.moveTo(6, 9), .curveTo(x1: 18, y1: 0, x2: 28, y2: 14, x: 40, y: 5)]
    private static let artHeight = 9.0, patternHeight = 7.0, bristleWeight = 3.0, widest = 10.0

    /// The drawing of `brush`, or nil for a brush with none (an empty tile).
    init?(_ brush: [String: Any]) {
        if let nib = calligraphicFromJson(brush) {
            let held = CalligraphicBrush(angle: nib.angle, roundness: nib.roundness, size: min(max(nib.size, 1), Self.widest))
            polygons = calligraphicShapes(Self.demo, held).map { $0.map { [$0.0, $0.1] } }
        } else if let art = artFromJson(brush, Self.artHeight) {
            // A fixed ribbon height, whatever the brush's own scale.
            polygons = artAlongPath(Self.demo, ArtBrush(
                artworkWidth: art.artworkWidth, artworkHeight: art.artworkHeight, artwork: art.artwork, scale: 100,
                flipAcross: art.flipAcross, flipAlong: art.flipAlong, strokeWeight: Self.artHeight))
        } else if let pat = patternFromJson(brush, Self.patternHeight) {
            polygons = patternAlongPath(Self.demo, PatternBrush(
                tileWidth: pat.tileWidth, tileHeight: pat.tileHeight, side: pat.side, scale: 100, spacing: pat.spacing,
                flipAcross: pat.flipAcross, flipAlong: pat.flipAlong, strokeWeight: Self.patternHeight))
        } else if let br = bristleFromJson(brush, Self.bristleWeight) {
            let w = Self.bristleWeight
            let held = BristleBrush(size: min(max(br.size * w, 1), Self.widest) / w, density: br.density,
                                    thickness: br.thickness, opacity: br.opacity, strokeWeight: w)
            lines = bristleStroke(Self.demo, held)
            lineWidth = held.lineWidth()
            opacity = held.alpha()
        } else {
            return nil
        }
        polygons.removeAll { $0.count < 3 }
    }
}

/// A preview's shapes, scaled to fit the place they are given, in its middle.
private struct BrushPreviewShape: Shape {
    let shapes: [[[Double]]]
    let closed: Bool

    static func scale(_ size: CGSize) -> CGFloat {
        min(size.width / BrushPreview.box.width, size.height / BrushPreview.box.height)
    }

    func path(in rect: CGRect) -> SwiftUI.Path {
        let k = Self.scale(rect.size), box = BrushPreview.box
        let at = { (p: [Double]) in
            CGPoint(x: rect.midX + (CGFloat(p[0]) - box.width / 2) * k, y: rect.midY + (CGFloat(p[1]) - box.height / 2) * k)
        }
        return SwiftUI.Path { path in
            for s in shapes where s.count >= 2 {
                path.addLines(s.map(at))
                if closed { path.closeSubpath() }
            }
        }
    }
}

struct BrushPreviewView: View {
    let brush: [String: Any]
    let color: SwiftUI.Color

    var body: some View {
        if let p = BrushPreview(brush) {
            GeometryReader { g in
                ZStack {
                    BrushPreviewShape(shapes: p.polygons, closed: true).fill(color)
                    // Each line on its own, as the web and Windows draw them:
                    // overlapping bristles build up.
                    ForEach(p.lines.indices, id: \.self) { i in
                        BrushPreviewShape(shapes: [p.lines[i]], closed: false)
                            .stroke(color.opacity(p.opacity),
                                    style: StrokeStyle(lineWidth: p.lineWidth * BrushPreviewShape.scale(g.size), lineCap: .round))
                    }
                }
            }
        } else {
            SwiftUI.Color.clear
        }
    }
}
