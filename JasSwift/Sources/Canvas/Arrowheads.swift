/// Arrowhead shape definitions and rendering.
///
/// Each shape is defined as a normalized path in a unit coordinate system:
/// - Pointing right (+x direction)
/// - Tip at origin (0, 0) for tip-at-end alignment
/// - Unit size (1.0 = stroke width at 100% scale)
///
/// At render time the shape is transformed: translate to endpoint,
/// rotate to match path tangent, scale by stroke_width × scale%.

import CoreGraphics

private enum ShapeStyle {
    case filled
    case outline
}

private struct ArrowShape {
    let cmds: [PathCommand]
    let style: ShapeStyle
    let back: Double
}

// MARK: - Shape definitions (unit coords, tip at (0,0), pointing right)

private let simpleArrowCmds: [PathCommand] = [
    .moveTo(0, 0), .lineTo(-4, -2), .lineTo(-4, 2), .closePath
]
private let openArrowCmds: [PathCommand] = [
    .moveTo(-4, -2), .lineTo(0, 0), .lineTo(-4, 2)
]
private let closedArrowCmds: [PathCommand] = [
    .moveTo(0, 0), .lineTo(-4, -2), .lineTo(-4, 2), .closePath,
    .moveTo(-4.5, -2), .lineTo(-4.5, 2)
]
private let stealthArrowCmds: [PathCommand] = [
    .moveTo(0, 0), .lineTo(-4.5, -1.8), .lineTo(-3, 0), .lineTo(-4.5, 1.8), .closePath
]
private let barbedArrowCmds: [PathCommand] = [
    .moveTo(0, 0),
    .curveTo(x1: -2, y1: -0.5, x2: -3.5, y2: -1.5, x: -4.5, y: -2),
    .lineTo(-3, 0), .lineTo(-4.5, 2),
    .curveTo(x1: -3.5, y1: 1.5, x2: -2, y2: 0.5, x: 0, y: 0),
    .closePath
]
private let halfArrowUpperCmds: [PathCommand] = [
    .moveTo(0, 0), .lineTo(-4, -2), .lineTo(-4, 0), .closePath
]
private let halfArrowLowerCmds: [PathCommand] = [
    .moveTo(0, 0), .lineTo(-4, 0), .lineTo(-4, 2), .closePath
]

private let circleR = 2.0
private let kk = 0.5522847498 // bezier circle constant
private let circleCmds: [PathCommand] = [
    .moveTo(0, 0),
    .curveTo(x1: 0, y1: -circleR * kk, x2: -circleR + circleR * kk, y2: -circleR, x: -circleR, y: -circleR),
    .curveTo(x1: -circleR - circleR * kk, y1: -circleR, x2: -2 * circleR, y2: -circleR * kk, x: -2 * circleR, y: 0),
    .curveTo(x1: -2 * circleR, y1: circleR * kk, x2: -circleR - circleR * kk, y2: circleR, x: -circleR, y: circleR),
    .curveTo(x1: -circleR + circleR * kk, y1: circleR, x2: 0, y2: circleR * kk, x: 0, y: 0),
    .closePath
]
private let squareCmds: [PathCommand] = [
    .moveTo(0, -2), .lineTo(-4, -2), .lineTo(-4, 2), .lineTo(0, 2), .closePath
]
private let diamondCmds: [PathCommand] = [
    .moveTo(0, 0), .lineTo(-2.5, -2), .lineTo(-5, 0), .lineTo(-2.5, 2), .closePath
]
private let slashCmds: [PathCommand] = [
    .moveTo(0.5, -2), .lineTo(-0.5, 2)
]

private func getShape(_ name: String) -> ArrowShape? {
    switch name {
    case "none", "":          return nil
    case "simple_arrow":      return ArrowShape(cmds: simpleArrowCmds, style: .filled, back: 4)
    case "open_arrow":        return ArrowShape(cmds: openArrowCmds, style: .outline, back: 4)
    case "closed_arrow":      return ArrowShape(cmds: closedArrowCmds, style: .filled, back: 4)
    case "stealth_arrow":     return ArrowShape(cmds: stealthArrowCmds, style: .filled, back: 3)
    case "barbed_arrow":      return ArrowShape(cmds: barbedArrowCmds, style: .filled, back: 3)
    case "half_arrow_upper":  return ArrowShape(cmds: halfArrowUpperCmds, style: .filled, back: 4)
    case "half_arrow_lower":  return ArrowShape(cmds: halfArrowLowerCmds, style: .filled, back: 4)
    case "circle":            return ArrowShape(cmds: circleCmds, style: .filled, back: 2 * circleR)
    case "open_circle":       return ArrowShape(cmds: circleCmds, style: .outline, back: 2 * circleR)
    case "square":            return ArrowShape(cmds: squareCmds, style: .filled, back: 4)
    case "open_square":       return ArrowShape(cmds: squareCmds, style: .outline, back: 4)
    case "diamond":           return ArrowShape(cmds: diamondCmds, style: .filled, back: 2.5)
    case "open_diamond":      return ArrowShape(cmds: diamondCmds, style: .outline, back: 2.5)
    case "slash":             return ArrowShape(cmds: slashCmds, style: .outline, back: 0.5)
    default:                  return nil
    }
}

private extension ArrowShape {
    /// The middle of the shape, along the path: negative, behind the tip.
    var middle: Double {
        let box = buildCGPath(cmds).boundingBoxOfPath
        return Double(box.midX)
    }
}

/// One end's arrowhead: its shape, its scale, and how far past the end of the
/// path it is moved (0, or half its length where its middle is to be there).
private func atEnd(_ stroke: Stroke, _ name: String, _ pct: Double) -> (shape: ArrowShape, scale: Double, past: Double)? {
    guard let shape = getShape(name) else { return nil }
    let scale = stroke.width * pct / 100.0
    return scale > 0 ? (shape, scale, stroke.arrowAlign == .centerAtEnd ? -shape.middle : 0) : nil
}

/// How far before each end of the path the line ends, for its arrowhead to take
/// over: 0 where there is none.
func arrowSetbacks(_ stroke: Stroke) -> (start: Double, end: Double) {
    func back(_ name: String, _ pct: Double) -> Double {
        atEnd(stroke, name, pct).map { max(($0.shape.back - $0.past) * $0.scale, 0) } ?? 0
    }
    return (back(stroke.startArrow.name, stroke.startArrowScale), back(stroke.endArrow.name, stroke.endArrowScale))
}

/// The arrowheads of `stroke` on the path `cmds`, in its coordinates, each with
/// whether it is filled with the stroke's colour; else it is white, with a line
/// around it. Rust's `arrowheads::heads`.
func arrowheadPaths(_ cmds: [PathCommand], _ stroke: Stroke) -> [(path: [PathCommand], filled: Bool)] {
    let ends = cmds.compactMap(\.endpoint)
    guard let start = ends.first, let end = ends.last else { return [] }
    let back = arrowSetbacks(stroke)
    let (startAngle, endAngle) = ArrowTrim.headAngles(cmds, startSetback: back.start, endSetback: back.end)
    return [(stroke.startArrow.name, stroke.startArrowScale, start, startAngle),
            (stroke.endArrow.name, stroke.endArrowScale, end, endAngle)].compactMap { name, pct, at, angle in
        guard let (shape, scale, past) = atEnd(stroke, name, pct) else { return nil }
        let (s, c) = (sin(angle), cos(angle))
        let placed = Transform(a: c * scale, b: s * scale, c: -s * scale, d: c * scale,
                               e: at.0 + c * past * scale, f: at.1 + s * past * scale)
        return (mapPathCommands(shape.cmds, placed), shape.style == .filled)
    }
}

/// Collect significant points from path commands for tangent computation.
func collectPoints(_ cmds: [PathCommand]) -> [(Double, Double)] {
    var pts: [(Double, Double)] = []
    for cmd in cmds {
        switch cmd {
        case .moveTo(let x, let y), .lineTo(let x, let y):
            pts.append((x, y))
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            pts.append((x1, y1)); pts.append((x2, y2)); pts.append((x, y))
        case .quadTo(let x1, let y1, let x, let y):
            pts.append((x1, y1)); pts.append((x, y))
        case .smoothCurveTo(let x2, let y2, let x, let y):
            pts.append((x2, y2)); pts.append((x, y))
        case .smoothQuadTo(let x, let y), .arcTo(_, _, _, _, _, let x, let y):
            pts.append((x, y))
        case .closePath:
            break
        }
    }
    return pts
}

/// Compute tangent angle at the start of a path (pointing away from path interior).
func startTangent(_ cmds: [PathCommand]) -> (Double, Double, Double) {
    let pts = collectPoints(cmds)
    if pts.isEmpty { return (0, 0, 0) }
    let (sx, sy) = pts[0]
    let threshold = 0.1
    for (nx, ny) in pts.dropFirst() {
        let dx = sx - nx, dy = sy - ny
        if dx * dx + dy * dy > threshold * threshold {
            return (sx, sy, atan2(dy, dx))
        }
    }
    return (sx, sy, Double.pi)
}

/// Compute tangent angle at the end of a path (pointing along path direction).
func endTangent(_ cmds: [PathCommand]) -> (Double, Double, Double) {
    let pts = collectPoints(cmds)
    if pts.isEmpty { return (0, 0, 0) }
    let (ex, ey) = pts.last!
    let threshold = 0.1
    for (px, py) in pts.dropLast().reversed() {
        let dx = ex - px, dy = ey - py
        if dx * dx + dy * dy > threshold * threshold {
            return (ex, ey, atan2(dy, dx))
        }
    }
    return (ex, ey, 0)
}

/// Build a CGPath from PathCommand array.
private func buildCGPath(_ cmds: [PathCommand]) -> CGPath {
    let path = CGMutablePath()
    for cmd in cmds {
        switch cmd {
        case .moveTo(let x, let y): path.move(to: CGPoint(x: x, y: y))
        case .lineTo(let x, let y): path.addLine(to: CGPoint(x: x, y: y))
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            path.addCurve(to: CGPoint(x: x, y: y),
                          control1: CGPoint(x: x1, y: y1),
                          control2: CGPoint(x: x2, y: y2))
        case .quadTo(let x1, let y1, let x, let y):
            path.addQuadCurve(to: CGPoint(x: x, y: y), control: CGPoint(x: x1, y: y1))
        case .closePath: path.closeSubpath()
        default: break
        }
    }
    return path
}

/// Draw the arrowheads of `stroke` on the path `cmds`.
///
/// ORIENTATION CONTRACT (ARROWFIX2 item 1, the trim-chord law): `cmds` MUST be
/// the ORIGINAL path, never the trimmed one. A head STANDS at the path's own end;
/// it is TURNED to the chord over the length it takes up, from where the line is
/// cut to that end (`ArrowTrim.headAngles`), so that a hook in the last hair of a
/// drawn line cannot swing it.
func drawArrowheads(_ ctx: CGContext, _ cmds: [PathCommand], _ stroke: Stroke, ink: CGColor, ground: CGColor,
                    paintFill: ((CGContext) -> Void)? = nil) {
    let back = arrowSetbacks(stroke)
    let (startAngle, endAngle) = ArrowTrim.headAngles(cmds, startSetback: back.start, endSetback: back.end)
    let (sx, sy, _) = startTangent(cmds), (ex, ey, _) = endTangent(cmds)
    for (name, pct, x, y, angle) in [(stroke.startArrow.name, stroke.startArrowScale, sx, sy, startAngle),
                                     (stroke.endArrow.name, stroke.endArrowScale, ex, ey, endAngle)] {
        guard let (shape, scale, past) = atEnd(stroke, name, pct) else { continue }
        var m = CGAffineTransform.identity
            .translatedBy(x: x, y: y)
            .rotated(by: angle)
            .scaledBy(x: scale, y: scale)
            .translatedBy(x: past, y: 0)
        guard let path = buildCGPath(shape.cmds).copy(using: &m) else { continue }
        ctx.saveGState()
        ctx.addPath(path)
        if shape.style == .filled {
            if let paintFill {
                paintFill(ctx)
            } else {
                ctx.setFillColor(ink)
                ctx.fillPath()
            }
        } else {
            ctx.setFillColor(ground)
            ctx.fillPath()
            ctx.addPath(path)
            ctx.setLineWidth(1.0)
            ctx.setLineCap(.butt)
            ctx.setLineJoin(.miter)
            ctx.setMiterLimit(10.0)
            ctx.setLineDash(phase: 0, lengths: [])
            if let paintFill {
                ctx.replacePathWithStrokedPath()
                paintFill(ctx)
            } else {
                ctx.setStrokeColor(ink)
                ctx.strokePath()
            }
        }
        ctx.restoreGState()
    }
}
