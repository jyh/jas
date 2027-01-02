import Foundation

// Outline Stroke: what an element becomes whose stroke is made a shape of its
// own (specification/STROKES.md, *Outline Stroke*). The shape looks as the
// canvas draws the stroke (`drawStroke`, `drawBrushedPath`); how the area is
// found is in StrokeArea.swift.
//
// The twin of jas_dioxus/src/geometry/outline_stroke.rs.

/// What `elem` becomes. nil when there is nothing in it to outline: no stroke
/// is drawn, it is a text or locked, or it reaches too far. `brushes` is the
/// library the strokes are drawn with.
func outlinedStroke(_ elem: Element, _ resolver: ElementResolver, brushes: [String: Any]) -> Element? {
    made(elem, resolver, [], brushes)
}

private func made(_ elem: Element, _ resolver: ElementResolver, _ open: [ElementRef], _ brushes: [String: Any]) -> Element? {
    if elem.isLocked { return nil }
    func all(_ children: [Element]) -> [Element]? {
        let new = children.map { made($0, resolver, open, brushes) }
        return new.contains { $0 != nil } ? zip(new, children).map { $0 ?? $1 } : nil
    }
    switch elem {
    case .text, .textPath: return nil
    case .group(let g): return all(g.children).map { .group(g.withChildren($0)) }
    case .layer(let l): return all(l.children).map { .layer(l.withChildren($0)) }
    case .live(.reference(let r)):
        guard !open.contains(r.target), let plain = r.detached(resolver)?.clearingIds() else { return nil }
        return made(plain, resolver, open + [r.target], brushes)?.withId(r.id)
    case .live(.transformed(let t)):
        let plain = t.released()
        guard case .live(.transformed(let t)) = plain else { return made(plain, resolver, open, brushes) }
        // What keeps its operation is taken as the shape it shows.
        guard var (shown, within) = drawnKept(t, resolver) else { return nil }
        if case .live(.reference) = t.child {
            // As above: no id of the original's, and not its lock.
            shown = shown.clearingIds()
            if case .group(let g) = shown { shown = .group(g.withChildren(g.children.map { $0.withLocked(false) })) }
        }
        guard let new = made(shown, within, open, brushes) else { return nil }
        return wearing(t, new.id == nil ? new.withId(t.child.id) : new, transform: t.transform)
    default: return shape(elem, resolver, brushes)
    }
}

/// Whether ``outlinedStroke(_:_:brushes:)`` would find a stroke to outline,
/// without reckoning it.
func hasStrokeToOutline(_ elem: Element, _ resolver: ElementResolver, open: [ElementRef] = []) -> Bool {
    if elem.isLocked { return false }
    switch elem {
    case .text, .textPath: return false
    case .group(let g): return g.children.contains { hasStrokeToOutline($0, resolver, open: open) }
    case .layer(let l): return l.children.contains { hasStrokeToOutline($0, resolver, open: open) }
    case .live(.reference(let r)):
        // The copy has a lock of its own; its original's does not count.
        guard !open.contains(r.target), let original = r.drawn(resolver)?.withLocked(false) else { return false }
        return hasStrokeToOutline(original, resolver, open: open + [r.target])
    case .live(.transformed(let t)): return hasStrokeToOutline(t.child, resolver, open: open)
    default: return isStroked(elem)
    }
}

private func widthPoints(_ elem: Element) -> [StrokeWidthPoint] {
    switch elem {
    case .line(let v): return v.widthPoints
    case .path(let v): return v.widthPoints
    default: return []
    }
}

/// A brush draws its stroke whatever the width; whether it is in a library is
/// seen when it is outlined.
private func isStroked(_ elem: Element) -> Bool {
    guard let s = elem.stroke else { return false }
    if s.width > 0 || !widthPoints(elem).isEmpty { return true }
    if case .path(let p) = elem { return p.strokeBrush != nil }
    return false
}

/// The path that is stroked, and the rule that says what is inside it.
private func strokedPath(_ elem: Element, _ resolver: ElementResolver) -> ([PathCommand], FillRule)? {
    guard case .live(let v) = elem else { return ShapeOutline(elem).map { ($0.cmds, $0.rule) } }
    var visiting = VisitSet()
    let shown: Outline
    switch v {
    case .compoundShape(let c): shown = c.evaluateWith(resolver, &visiting)
    case .recorded(let r): shown = r.evaluateWith(resolver, &visiting)
    case .generated(let g): shown = g.evaluateWith(resolver, &visiting)
    default: return nil
    }
    return (shown.toPath(), FillRule(boolResultFillRule))
}

/// A shape and what it is painted with.
private struct Inked {
    let shape: Element
    let fill: Fill
    /// Whether the stroke's gradient lies over the colour.
    var graded = true
}

/// What a shape that is no container becomes.
private func shape(_ elem: Element, _ resolver: ElementResolver, _ brushes: [String: Any]) -> Element? {
    guard isStroked(elem), let s = elem.stroke, let (d, rule) = strokedPath(elem, resolver) else { return nil }
    var parts: [Inked]?
    if case .path(let p) = elem, let slug = p.strokeBrush, let master = brush(slug, in: brushes) {
        parts = brushed(p, s, effectiveBrush(master: master, overrides: p.strokeBrushOverrides))
    }
    let inked = parts ?? drawn(elem, s, d, rule)
    if inked.isEmpty { return nil }
    let old = strokeGradientBox(elem)
    let gradient = elem.strokeGradient.flatMap { isDrawn($0) ? $0 : nil }
    var children = inked.map { part in
        let over = part.graded ? gradient.map { keptInPlace($0, old: old, new: strokeGradientBox(part.shape), through: nil) } : nil
        return withFillGradient(withFill(part.shape, fill: part.fill), fillGradient: over)
    }
    if elem.fill != nil || elem.fillGradient != nil {
        children.insert(withoutStroke(elem, old), at: 0)
    }
    var worn = CommonWorn(of: elem)
    worn.toolOrigin = nil
    return worn.on(children.count == 1 ? children[0] : .group(Group(children: children)))
}

/// Whether a gradient is drawn, and not the colour under it.
private func isDrawn(_ g: Gradient) -> Bool {
    g.stops.count > 1 && g.type != .freeform
}

/// The box a shape's gradients are laid out on.
private func strokeGradientBox(_ elem: Element) -> GradientBBox {
    let box = ShapeOutline(elem)?.box ?? .zero
    return (Double(box.origin.x), Double(box.origin.y), Double(box.size.width), Double(box.size.height))
}

/// `elem` with its fill alone, for a place in a group that wears the rest. A
/// path lays its gradient over its stroke too, so the gradient is told anew.
private func withoutStroke(_ elem: Element, _ old: GradientBBox) -> Element {
    var plain = withStrokeGradient(withStroke(elem, stroke: nil), strokeGradient: nil)
    if case .path(var p) = plain {
        (p.widthPoints, p.strokeBrush, p.strokeBrushOverrides) = ([], nil, nil)
        plain = .path(p)
    }
    plain = CommonWorn().on(plain)
    guard let g = elem.fillGradient, isDrawn(g) else { return plain }
    return withFillGradient(plain, fillGradient: keptInPlace(g, old: old, new: strokeGradientBox(plain), through: nil))
}

/// The same area wound one way, so that no two of them undo each other.
private func wound(_ o: Outline) -> Outline {
    Outline(o.rings.map { outlineRingArea($0) < 0 ? $0.reversed().map { $0.reversed() } : $0 }, rule: o.rule)
}

/// A stroke without a brush: the line, and the arrowheads that are not one
/// with it.
private func drawn(_ elem: Element, _ s: Stroke, _ d: [PathCommand], _ rule: FillRule) -> [Inked] {
    let widths = widthPoints(elem)
    let arrows: Bool
    switch elem {
    case .line, .polyline, .path: arrows = true
    default: arrows = false
    }
    let back = arrows ? arrowSetbacks(s) : (start: 0, end: 0)
    let cut = back.start > 0 || back.end > 0 ? ArrowTrim.trimPath(d, startSetback: back.start, endSetback: back.end) : nil
    let line = cut ?? d
    let align = s.on(closed: isClosedPath(d))
    let width = align == .center ? s.width : s.width * 2
    let pen = StrokePen(width: width, join: s.linejoin, miter: s.miterLimit)
    var c = StrokeCovering()
    var widest = width
    if !widths.isEmpty {
        let outlines: [StrokeOutline]
        if line.count == 2, case .moveTo(let x1, let y1) = line[0], case .lineTo(let x2, let y2) = line[1] {
            outlines = [variableWidthOutlineLine(x1: x1, y1: y1, x2: x2, y2: y2, widthPoints: widths, linecap: s.linecap)]
        } else {
            outlines = variableWidthOutlines(line, widthPoints: widths, linecap: s.linecap)
        }
        c.line = outlines.map { Outline(points: flattenOutline($0, arcSteps: capArcSteps).map { ($0.x, $0.y) }, rule: .nonzero) }
        widest = widths.reduce(0) { fmax(fmax($0, 2 * $1.widthLeft), 2 * $1.widthRight) }
    } else {
        let dashed = !s.dashPattern.isEmpty
        if dashed && dashCount(linesOf(line, s.linecap), s.dashPattern) > Double(mostPieces) { return [] }
        if dashed && s.dashAlignAnchors {
            let dashes = DashRenderer.expandDashedStroke(path: line, dashArray: s.dashPattern, alignAnchors: true).flatMap { $0 }
            c.line = strokePieces(linesOf(dashes, s.linecap), pen)
        } else {
            var lines = linesOf(line, s.linecap)
            if case .ellipse = elem {
                // It is drawn as a line that comes back, and is not joined there.
                for i in lines.indices { lines[i].closed = false }
            }
            if dashed {
                lines = lines.flatMap { dashesOf($0, s.dashPattern, s.dashOffset) }
            }
            c.line = strokePieces(lines, pen)
        }
        switch align {
        case .center: break
        case .inside: c.within = Outline(path: d, rule: BoolFillRule(rule))
        case .outside: c.without.append(Outline(path: d, rule: .evenodd))
        }
    }
    // The end that was cut for a head is square, whatever the cap.
    if let cut, s.linecap != .butt, let past = ArrowTrim.pastEnds(cut, width: widest) {
        for (setback, end) in [(back.start, past.start), (back.end, past.end)] where setback > 0 {
            c.without.append(Outline(path: end, rule: .nonzero))
        }
    }
    let ink = Fill(color: s.color, opacity: s.opacity)
    let heads = arrows ? arrowheadPaths(d, s) : []
    c.beside = heads.filter(\.filled).map { wound(Outline(path: $0.path, rule: .nonzero)) }
    var parts = strokeArea(c, widest).flatMap { resultOfOutline($0, asPath: false) }.map { [Inked(shape: $0, fill: ink)] } ?? []
    // A hollow head is white, with a line of 1 pt round it.
    let thin = StrokePen(width: 1, join: .miter, miter: 10)
    for head in heads where !head.filled {
        parts.append(Inked(shape: .path(Path(d: head.path, fillRule: .nonzero)), fill: Fill(color: .white, opacity: s.opacity), graded: false))
        let round = StrokeCovering(line: strokePieces(linesOf(head.path, .butt), thin))
        if let shape = strokeArea(round, 1).flatMap({ resultOfOutline($0, asPath: false) }) {
            parts.append(Inked(shape: shape, fill: ink))
        }
    }
    return parts
}

/// The stroke as a brush draws it. nil for a brush that draws none.
private func brushed(_ p: Path, _ s: Stroke, _ brush: [String: Any]) -> [Inked]? {
    let pieces = pathPieces(p.d)
    let ink = Fill(color: s.color, opacity: s.opacity)
    func points(_ polygon: [[Double]]) -> [Pt] { polygon.map { ($0[0], $0[1]) } }
    let polygons: [[Pt]]
    if let b = calligraphicFromJson(brush) {
        polygons = pieces.flatMap { calligraphicShapes($0, b) }
    } else if let b = artFromJson(brush, s.width) {
        polygons = pieces.flatMap { artAlongPath($0, b) }.map(points)
    } else if let b = patternFromJson(brush, s.width) {
        polygons = pieces.flatMap { patternAlongPath($0, b) }.map(points)
    } else if let b = bristleFromJson(brush, s.width) {
        // Bristles build up where they cross, so each is a shape of its own, at
        // the brush's opacity; the stroke's does not count.
        let pen = StrokePen(width: b.lineWidth(), join: .miter, miter: 10)
        return pieces.flatMap { bristleStroke($0, b) }.filter { $0.count > 1 }.compactMap { bristle in
            let line = points(bristle).enumerated().map { i, p -> PathCommand in i == 0 ? .moveTo(p.0, p.1) : .lineTo(p.0, p.1) }
            let c = StrokeCovering(line: strokePieces(linesOf(line, .round), pen))
            return strokeArea(c, pen.width).flatMap { resultOfOutline($0, asPath: false) }
                .map { Inked(shape: $0, fill: Fill(color: s.color, opacity: b.alpha())) }
        }
    } else {
        return nil
    }
    if polygons.count > mostPieces { return [] }
    let c = StrokeCovering(line: polygons.filter { $0.count > 2 }.map { wound(Outline(points: $0, rule: .nonzero)) })
    // The polygons are as fine as they are, however thin the line.
    return strokeArea(c, fmax(s.width, 1)).flatMap { resultOfOutline($0, asPath: false) }.map { [Inked(shape: $0, fill: ink)] } ?? []
}
