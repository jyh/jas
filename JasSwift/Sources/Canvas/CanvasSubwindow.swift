import SwiftUI
import AppKit

/// Axis-aligned bounding box for the canvas coordinate space.
public struct CanvasBoundingBox: Equatable {
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double

    public init(x: Double = 0, y: Double = 0, width: Double = 800, height: Double = 600) {
        self.x = x; self.y = y; self.width = width; self.height = height
    }
}

// MARK: - Brush registry
//
// drawElementBody needs brush parameters keyed by the strokeBrush
// "<library>/<brush>" slug carried on each Path. Threading
// brushLibraries through every drawing helper signature would be
// invasive; the canvas is single-threaded UI, so a file-local
// `var` suffices. AppState updates this before each render.

private var _currentBrushLibraries: [String: Any] = [:]

/// Row 303: ONE lock for every read and write of the registry. The canvas is
/// single-threaded in the app, but Swift Testing runs tests in parallel and
/// three parties write this value (the brush render tests, every paint's
/// `installCanvasBrushRegistry`, the Brush Options effects' `syncCanvasBrushes`),
/// so a test that set it and then painted could paint with another test's
/// libraries. Recursive, so a transaction may set it inside its own body.
private let canvasBrushRegistryLock = NSRecursiveLock()

public func setCanvasBrushLibraries(_ libs: [String: Any]) {
    canvasBrushRegistryLock.lock()
    defer { canvasBrushRegistryLock.unlock() }
    _currentBrushLibraries = libs
}

/// Run `body` holding the registry (row 303): no writer on another thread can
/// change it until `body` returns. For code that sets the registry and then
/// paints with it, which is what a render test does.
func withCanvasBrushRegistry<T>(_ body: () throws -> T) rethrows -> T {
    canvasBrushRegistryLock.lock()
    defer { canvasBrushRegistryLock.unlock() }
    return try body()
}

/// The registry's current libraries, read under its lock (row 303).
func canvasBrushLibrariesSnapshot() -> [String: Any] {
    canvasBrushRegistryLock.lock()
    defer { canvasBrushRegistryLock.unlock() }
    return _currentBrushLibraries
}

/// Install the model's brush libraries into the canvas registry, so the paint
/// about to happen can resolve `strokeBrush` slugs.
///
/// WHY THIS EXISTS. The declaration above says "AppState updates this before
/// each render." Nothing did. The only callers were three Brush Options dialog
/// modes (`create`, `library_edit`, `instance_edit`) inside YamlToolEffects, so
/// `_currentBrushLibraries` stayed EMPTY for a whole session unless the artist
/// happened to open that dialog and edit a brush — and every brushed path,
/// imported or freshly applied, fell through `lookupBrush` -> nil to a plain
/// stroke. JYH found it by opening a document with a brushed stroke and asking
/// why it looked ordinary (2026-08-05).
///
/// Rust has never had this bug: `canvas::render::render()` installs the
/// registry at the top of every paint, guard-restored on exit. This is that,
/// mirrored. Cheap by construction — the dictionary is shared, not copied
/// deeply, and the paint is already O(elements).
///
/// LIMIT, stated rather than hidden: a unit test can prove this function
/// populates the registry, but not that `draw(_:)` calls it. That one line is
/// covered only by an artist looking at the canvas — which is precisely how the
/// bug was found, and why the render tests never caught it: they seed the
/// registry by hand (`installThinCalligraphicBrush`), supplying the one value
/// production never supplied.
public func installCanvasBrushRegistry(from model: Model) {
    let libs = (model.stateStore.getDataPath("brush_libraries") as? [String: Any]) ?? [:]
    setCanvasBrushLibraries(libs)
}

// MARK: - Reference resolution (REFERENCE_GRAPH.md Phase 1b)
//
// The live element draw arm resolves by-id references against a
// render-scoped id→element index, rebuilt each paint from the document
// (the rebuild strategy; the persistent-incremental index is Phase 4).
// As with the brush registry above, threading a resolver through every
// drawing helper signature would be invasive, so it is installed for the
// duration of `draw(_:)`, for the thread that paints: a paint never waits, and
// two paints on two threads each keep their own. This is Rust's render-scoped
// thread-local `CURRENT_REF_INDEX` / `RenderResolver`. The cycle-guard
// `VisitSet` is never held here — it stays a fresh local per top-level
// `evaluateWith`, matching the reference.

private let refResolverKey = "jas.canvas.refResolver"
private var _currentRefResolver: ElementResolver {
    get { Thread.current.threadDictionary[refResolverKey] as? ElementResolver ?? NullResolver() }
    set { Thread.current.threadDictionary[refResolverKey] = newValue }
}

/// Install `resolver` as the current render's reference resolver. The
/// caller restores the prior value after the paint (see `draw(_:)`).
private func setCanvasRefResolver(_ resolver: ElementResolver) {
    _currentRefResolver = resolver
}

/// `body` with the live copies looked up in `resolver`: the seam for a test that
/// draws an element without a canvas.
func withCanvasRefResolver<T>(_ resolver: ElementResolver, _ body: () throws -> T) rethrows -> T {
    let prior = _currentRefResolver
    _currentRefResolver = resolver
    defer { _currentRefResolver = prior }
    return try body()
}

private func lookupBrush(_ slug: String) -> [String: Any]? {
    brush(slug, in: canvasBrushLibrariesSnapshot())
}

/// Whether the brush `slug` of `libs`, with `overrides` laid over it, draws a
/// stroke itself: it is found, and is of a type a stroke is drawn with and has
/// what that type needs. Otherwise the plain stroke is drawn (STROKES.md,
/// *Brushes*).
func brushDraws(_ libs: [String: Any], _ slug: String, overrides: String?) -> Bool {
    guard let master = brush(slug, in: libs) else { return false }
    let b = effectiveBrush(master: master, overrides: overrides)
    return calligraphicFromJson(b) != nil || artFromJson(b, 1) != nil
        || patternFromJson(b, 1) != nil || bristleFromJson(b, 1) != nil
}

/// The brush `slug` (`<library>/<brush>`) names in `libs`.
private func brush(_ slug: String, in libs: [String: Any]) -> [String: Any]? {
    guard let sep = slug.firstIndex(of: "/") else { return nil }
    let libId = String(slug[..<sep])
    let brushSlug = String(slug[slug.index(after: sep)...])
    guard let lib = libs[libId] as? [String: Any],
          let brushes = lib["brushes"] as? [[String: Any]] else {
        return nil
    }
    return brushes.first { ($0["slug"] as? String) == brushSlug }
}

func calligraphicFromJson(_ brush: [String: Any]) -> CalligraphicBrush? {
    guard (brush["type"] as? String) == "calligraphic" else { return nil }
    return CalligraphicBrush(angle: artNum(brush["angle"]) ?? 0.0, roundness: artNum(brush["roundness"]) ?? 100.0,
                             size: artNum(brush["size"]) ?? 5.0)
}

/// Render a brushed Path: compute the Calligraphic outline polygon
/// and fill it with the path's stroke colour. Returns true if the
/// brushed render handled the path; false to fall back to the plain
/// stroke pipeline (missing brush, non-Calligraphic type).
private func artNum(_ v: Any?) -> Double? {
    jsonNumber(v)
}

/// Build an `ArtBrush` from the library JSON (inline polygon artwork
/// `artwork: { width, height, polygons: [[[x, y], ...], ...] }`).
func artFromJson(_ brush: [String: Any], _ strokeWeight: Double) -> ArtBrush? {
    guard (brush["type"] as? String) == "art",
          let aw = brush["artwork"] as? [String: Any],
          let width = artNum(aw["width"]), let height = artNum(aw["height"]),
          let polysAny = aw["polygons"] as? [Any] else { return nil }
    let artwork: [[[Double]]] = polysAny.compactMap { polyAny in
        guard let poly = polyAny as? [Any] else { return nil }
        return poly.compactMap { ptAny -> [Double]? in
            guard let pt = ptAny as? [Any], pt.count >= 2,
                  let x = artNum(pt[0]), let y = artNum(pt[1]) else { return nil }
            return [x, y]
        }
    }
    return ArtBrush(artworkWidth: width, artworkHeight: height, artwork: artwork,
                    scale: artNum(brush["scale"]) ?? 100.0,
                    flipAcross: jsonBool(brush["flip_across"]) ?? false,
                    flipAlong: jsonBool(brush["flip_along"]) ?? false,
                    strokeWeight: strokeWeight)
}

/// Parse a `{ width, height, polygons }` object into (width, height, polygons).
private func artPolygons(_ obj: [String: Any]) -> (Double, Double, [[[Double]]])? {
    guard let width = artNum(obj["width"]), let height = artNum(obj["height"]),
          let polysAny = obj["polygons"] as? [Any] else { return nil }
    let polys: [[[Double]]] = polysAny.compactMap { polyAny in
        guard let poly = polyAny as? [Any] else { return nil }
        return poly.compactMap { ptAny -> [Double]? in
            guard let pt = ptAny as? [Any], pt.count >= 2,
                  let x = artNum(pt[0]), let y = artNum(pt[1]) else { return nil }
            return [x, y]
        }
    }
    return (width, height, polys)
}

/// Build a `PatternBrush` from the library JSON (inline `tiles.side`).
func patternFromJson(_ brush: [String: Any], _ strokeWeight: Double) -> PatternBrush? {
    guard (brush["type"] as? String) == "pattern",
          let tiles = brush["tiles"] as? [String: Any],
          let side = tiles["side"] as? [String: Any],
          let (width, height, polys) = artPolygons(side) else { return nil }
    return PatternBrush(tileWidth: width, tileHeight: height, side: polys,
                        scale: artNum(brush["scale"]) ?? 100.0,
                        spacing: artNum(brush["spacing"]) ?? 0.0,
                        flipAcross: jsonBool(brush["flip_across"]) ?? false,
                        flipAlong: jsonBool(brush["flip_along"]) ?? false,
                        strokeWeight: strokeWeight)
}

/// Build a `BristleBrush` from the library JSON.
func bristleFromJson(_ brush: [String: Any], _ strokeWeight: Double) -> BristleBrush? {
    guard (brush["type"] as? String) == "bristle" else { return nil }
    return BristleBrush(size: artNum(brush["size"]) ?? 3.0,
                        density: artNum(brush["density"]) ?? 50.0,
                        thickness: artNum(brush["thickness"]) ?? 30.0,
                        opacity: artNum(brush["opacity"]) ?? 30.0,
                        strokeWeight: strokeWeight)
}

private func drawBrushedPath(_ ctx: CGContext, _ v: Path, _ stroke: Stroke, box: CGRect) -> Bool {
    guard let slug = v.strokeBrush, let master = lookupBrush(slug) else {
        return false
    }
    // Row 410: the element's per-instance overrides are laid over the master
    // at render time (state.yaml stroke_brush_overrides), by the shared law.
    let brush = effectiveBrush(master: master, overrides: v.strokeBrushOverrides)
    let color = cgColor(stroke), strokeWeight = stroke.width, strokeOpacity = stroke.opacity
    let gradient = v.strokeGradient.flatMap { makeCGGradient($0) == nil ? nil : $0 }

    /// The polygons as one shape.
    func fillPolygons(_ polygons: [[(Double, Double)]]) {
        let areas = polygons.filter { $0.count >= 3 }
        if areas.isEmpty { return }
        ctx.beginPath()
        for pts in areas {
            ctx.move(to: CGPoint(x: pts[0].0, y: pts[0].1))
            for p in pts.dropFirst() {
                ctx.addLine(to: CGPoint(x: p.0, y: p.1))
            }
            ctx.closePath()
        }
        if let gradient {
            fillCurrentPathWithGradient(ctx, gradient, box, .nonzero, opacity: strokeOpacity)
        } else {
            ctx.setFillColor(color)
            ctx.fillPath()
        }
    }

    // A brush runs over each piece of the path.
    let pieces = pathPieces(v.d)

    // Calligraphic: a variable-width outline of each piece, in one fill for all
    // the pieces: a faded stroke is no darker where two cross.
    if let cal = calligraphicFromJson(brush) {
        fillPolygons(pieces.map { calligraphicOutline($0, cal) })
        return true
    }

    // Art: one artwork warped along the path; fill each warped polygon.
    if let art = artFromJson(brush, strokeWeight) {
        for poly in pieces.flatMap({ artAlongPath($0, art) }) {
            fillPolygons([poly.map { ($0[0], $0[1]) }])
        }
        return true
    }

    // Pattern: side tile repeated along the path; fill each warped tile.
    if let pat = patternFromJson(brush, strokeWeight) {
        for poly in pieces.flatMap({ patternAlongPath($0, pat) }) {
            fillPolygons([poly.map { ($0[0], $0[1]) }])
        }
        return true
    }

    // Bristle: stroke N offset bristle lines in the stroke paint with
    // per-bristle alpha (they overlap and build up).
    if let br = bristleFromJson(brush, strokeWeight) {
        let lines = pieces.flatMap { bristleStroke($0, br) }
        if lines.isEmpty { return true }
        ctx.setLineWidth(br.lineWidth())
        ctx.setLineCap(.round)
        if let gradient {
            for line in lines where line.count >= 2 {
                ctx.beginPath()
                ctx.move(to: CGPoint(x: line[0][0], y: line[0][1]))
                for p in line.dropFirst() {
                    ctx.addLine(to: CGPoint(x: p[0], y: p[1]))
                }
                ctx.replacePathWithStrokedPath()
                fillCurrentPathWithGradient(ctx, gradient, box, .nonzero, opacity: br.alpha())
            }
        } else {
            let (r, g, b, _) = stroke.color.toRgba()
            ctx.setStrokeColor(CGColor(srgbRed: r, green: g, blue: b,
                                       alpha: _knockoutShapeOpaque ? 1 : br.alpha()))
            for line in lines where line.count >= 2 {
                ctx.beginPath()
                ctx.move(to: CGPoint(x: line[0][0], y: line[0][1]))
                for p in line.dropFirst() {
                    ctx.addLine(to: CGPoint(x: p[0], y: p[1]))
                }
                ctx.strokePath()
            }
        }
        return true
    }

    return false  // other brush types → plain stroke fallback
}

/// How far perpendicular to a path's spine the brush `slug` (with `overrides`
/// and `strokeWeight`) can paint, for `paintedBox`. Mirrors Rust `brush_stroke_reach`.
/// - `nil`: `slug` is not in the installed libraries (box unknown).
/// - `.some(.some(reach))`: a brush type this renderer draws; no pixel reaches
///   further than `reach` from the path geometry.
/// - `.some(.none)`: a brush type that falls back to the plain stroke.
internal func brushStrokeReach(_ slug: String, overrides: String?, strokeWeight: Double) -> Double?? {
    guard let master = lookupBrush(slug) else { return nil }
    let brush = effectiveBrush(master: master, overrides: overrides)
    if let cal = calligraphicFromJson(brush) {
        return .some(abs(cal.size) * max(abs(cal.roundness) / 100.0, 1.0) / 2.0)
    }
    if let art = artFromJson(brush, strokeWeight) {
        let hOut = abs((art.scale / 100.0) * art.strokeWeight)
        var maxRel = 0.0
        if art.artworkHeight > 0 {
            for poly in art.artwork {
                for pt in poly {
                    maxRel = max(maxRel, abs((pt[1] - art.artworkHeight / 2.0) / art.artworkHeight))
                }
            }
        }
        return .some(maxRel * hOut)
    }
    if let pat = patternFromJson(brush, strokeWeight) {
        let ribbon = abs((pat.scale / 100.0) * pat.strokeWeight)
        var maxRel = 0.0
        if pat.tileHeight > 0 {
            for poly in pat.side {
                for pt in poly {
                    maxRel = max(maxRel, abs((pt[1] - pat.tileHeight / 2.0) / pat.tileHeight))
                }
            }
        }
        return .some(maxRel * ribbon)
    }
    if let br = bristleFromJson(brush, strokeWeight) {
        let bw = abs(br.size * br.strokeWeight)
        return .some(bw / 2.0 + br.lineWidth() * 10.0)
    }
    return .some(nil)
}

// MARK: - Element drawing

private func cgColor(_ c: Color, opacity: Double) -> CGColor {
    let (r, g, b, a) = c.toRgba()
    return CGColor(srgbRed: r, green: g, blue: b, alpha: _knockoutShapeOpaque ? 1 : a * opacity)
}

/// A paint's colour, as see-through as its colour and its own opacity make it.
/// Everything a fill or a stroke draws takes its colour here: the body, a
/// brush, a varying width, the arrowheads.
private func cgColor(_ fill: Fill) -> CGColor { cgColor(fill.color, opacity: fill.opacity) }
private func cgColor(_ stroke: Stroke) -> CGColor { cgColor(stroke.color, opacity: stroke.opacity) }

/// Fill then stroke one piece of CoreText text: stroke over fill, centred on
/// each letter's edge (row 578). Keeping fill and stroke as two passes ensures
/// fill and stroke opacities stay independent, neighbor strokes never draw
/// under neighbor fills, and CoreText honours the context stroke via
/// `kCTForegroundColorFromContextAttributeName`.
private func drawTextLine(_ ctx: CGContext, _ attrStr: NSAttributedString, at pos: CGPoint,
                          fill: Fill?, stroke: Stroke?, hasTspanFill: Bool = false) {
    if fill != nil || hasTspanFill {
        ctx.setTextDrawingMode(.fill)
        ctx.textPosition = pos
        CTLineDraw(CTLineCreateWithAttributedString(attrStr), ctx)
    }
    if let stroke = stroke {
        let m = NSMutableAttributedString(attributedString: attrStr)
        let full = NSRange(location: 0, length: m.length)
        m.removeAttribute(.foregroundColor, range: full)
        m.removeAttribute(.strokeWidth, range: full)
        m.removeAttribute(.strokeColor, range: full)
        m.addAttribute(NSAttributedString.Key(kCTForegroundColorFromContextAttributeName as String),
                       value: true, range: full)
        ctx.saveGState()
        setStroke(ctx, stroke, width: stroke.width, cap: stroke.linecap)
        ctx.setTextDrawingMode(.stroke)
        ctx.textPosition = pos
        CTLineDraw(CTLineCreateWithAttributedString(m), ctx)
        ctx.restoreGState()
    }
}

/// Fill then stroke one text-decoration bar (underline or strike-through).
private func drawTextDecoration(_ ctx: CGContext, rect: CGRect, fill: Fill?, stroke: Stroke?) {
    if let fill = fill {
        ctx.setFillColor(letterColor(fill).cgColor)
        ctx.fill(rect)
    }
    if let stroke = stroke {
        ctx.saveGState()
        setStroke(ctx, stroke, width: stroke.width, cap: stroke.linecap)
        ctx.stroke(rect)
        ctx.restoreGState()
    }
}

/// A line of text with a range moved along it or with a transform of its own, range
/// by range: each after the one before, raised and turned as it says, the
/// lines it wears in its frame. Mirrors Rust `emit_segmented_text`.
private func drawRangeByRange(_ ctx: CGContext, _ v: Text, _ color: NSColor) {
    let ranges = v.tspans.filter { !$0.content.isEmpty }.map { t in
        let size = pieceSize(t, text: v.fontSize), style = t.fontStyle ?? v.fontStyle
        let face = resolveFace(family: t.fontFamily ?? v.fontFamily, weight: t.fontWeight ?? v.fontWeight,
                               italic: style == "italic" || style == "oblique", size: size)
        let effFill = t.effectiveFill(v.fill)
        let effStroke = t.effectiveStroke(v.stroke)
        let attrStr = NSAttributedString(string: t.content, attributes: face.attributes(letterColor(effFill)))
        let letters = CTLineCreateWithAttributedString(attrStr)
        return (t, size, effFill, effStroke, attrStr, CTLineGetTypographicBounds(letters, nil, nil, nil))
    }
    var x = v.x + v.anchorShift(ranges.reduce(0) { $0 + ($1.0.dx ?? 0) * $1.1 + $1.5 * ownScale($1.0).h })
    for (t, size, effFill, effStroke, attrStr, width) in ranges {
        x += (t.dx ?? 0) * size
        ctx.saveGState()
        let scale = ownScale(t)
        ctx.translateBy(x: x, y: v.y + 0.8 * v.fontSize + pieceDown(t, text: v.fontSize, lineDown: 0))
        applyTransform(ctx, t.transform)
        ctx.scaleBy(x: scale.h, y: scale.v)
        ctx.rotate(by: (t.rotate ?? 0) * (Double.pi / 180))
        let decoFill = t.textDecoration != nil ? effFill : v.fill
        let decoStroke = t.textDecoration != nil ? effStroke : v.stroke
        let lines = linesWorn(v.textDecoration, t, size)
        for l in lines where l.below > 0 {
            drawTextDecoration(ctx, rect: CGRect(x: 0, y: l.below - l.thick / 2, width: width, height: l.thick), fill: decoFill, stroke: decoStroke)
        }
        drawTextLine(ctx, attrStr, at: .zero, fill: effFill, stroke: effStroke)
        for l in lines where l.below < 0 {
            drawTextDecoration(ctx, rect: CGRect(x: 0, y: l.below - l.thick / 2, width: width, height: l.thick), fill: decoFill, stroke: decoStroke)
        }
        ctx.restoreGState()
        x += width * scale.h
    }
}

/// The colour of a text's letters: no fill draws none, as for a shape.
private func letterColor(_ fill: Fill?) -> NSColor {
    guard let fill else { return .clear }
    let (r, g, b, a) = fill.color.toRgba()
    return NSColor(red: r, green: g, blue: b, alpha: _knockoutShapeOpaque ? 1 : a * fill.opacity)
}

// MARK: - A7 knockout SHAPE mode (the Swift spelling of jas_dioxus's
// `element_render::OpaqueShape`)
//
// AMENDMENT A7 (ratified 2026-11-21): a knockout child's SHAPE is the union of
// its painted geometry under its clips; opacity, brush and stop alpha, blend
// and masks do not reduce it, and THE SHAPE IS THE CALLER'S. CoreGraphics has
// no decorator seam, so the walk sets this flag while it draws a child a
// second time as its shape artwork, and the element drawing reads it at its
// three choke points: the colour (`cgColor`, gradient stops, bristles), the
// element alpha (`setElementAlpha`) and the element blend
// (`setElementBlend`); `drawElement` drops an active mask while it is set.
//
// Row 419: the mode is TASK-LOCAL, bound only for the paint that entered it.
// It was one process-global `var` on the premise "one paint at a time on the
// main thread", and Swift Testing paints on several threads at once: a paint
// inside another thread's knockout window came out opaque (jyh/jas #1270's
// Swift lane, alpha 255 for 32). A task-local bound from synchronous code is
// bound for the current thread, so the canvas's own single-threaded walk is
// unchanged.
private enum KnockoutShapeMode {
    @TaskLocal static var opaque = false
}

/// True while the current paint draws a knockout child as its SHAPE.
internal var _knockoutShapeOpaque: Bool { KnockoutShapeMode.opaque }

/// Run `body` in knockout SHAPE mode, the prior mode back after: the walk's
/// one way into shape mode, visible only to the paint that runs `body`.
internal func withKnockoutShapeOpaque<T>(_ body: () throws -> T) rethrows -> T {
    try KnockoutShapeMode.$opaque.withValue(true, operation: body)
}

/// `ctx.setAlpha` for an element's own opacity product; 1 in shape mode.
private func setElementAlpha(_ ctx: CGContext, _ a: CGFloat) {
    ctx.setAlpha(_knockoutShapeOpaque ? 1 : a)
}

/// `ctx.setBlendMode` for an element's own blend; Normal in shape mode.
private func setElementBlend(_ ctx: CGContext, _ m: BlendMode) {
    ctx.setBlendMode(_knockoutShapeOpaque ? .normal : cgBlendMode(m))
}

/// Draw an element apart and put the picture down once, with the mode, the
/// opacity and the parents' alpha spent there (OPACITY.md, Blending and Fading).
/// The layer is as large as the element reaches, where that is known, so a
/// thousand faded shapes do not pay for a thousand pages. Rust's `draw_apart`.
private func drawApart(_ ctx: CGContext, _ elem: Element, ancestorVis: Visibility, ancestorAlpha: Double) {
    ctx.saveGState()
    let seen = madeBoldSeenThrough(elem)
    ctx.setAlpha(CGFloat(ancestorAlpha * elementOpacity(elem) * (seen?.alpha ?? 1)))
    setElementBlend(ctx, elem.blendMode)
    if let (x, y, w, h) = paintedBox(elem, _currentRefResolver) {
        beginLayer(ctx, in: CGRect(x: x, y: y, width: w, height: h))
    } else {
        beginLayer(ctx)
    }
    ctx.setAlpha(1)
    ctx.setBlendMode(.normal)
    drawElementBody(ctx, (seen?.solid ?? elem).withCommon(opacity: 1, blendMode: .normal), ancestorVis: ancestorVis, ancestorAlpha: 1)
    ctx.endTransparencyLayer()
    ctx.restoreGState()
}

/// Map a BlendMode to its CoreGraphics counterpart. CoreGraphics natively
/// supports all 16 of the Opacity panel's modes. `.normal` maps to
/// `.normal` (i.e. `kCGBlendModeNormal`), the default source-over behavior.
internal func cgBlendMode(_ m: BlendMode) -> CGBlendMode {
    switch m {
    case .normal:      return .normal
    case .darken:      return .darken
    case .multiply:    return .multiply
    case .colorBurn:   return .colorBurn
    case .lighten:     return .lighten
    case .screen:      return .screen
    case .colorDodge:  return .colorDodge
    case .overlay:     return .overlay
    case .softLight:   return .softLight
    case .hardLight:   return .hardLight
    case .difference:  return .difference
    case .exclusion:   return .exclusion
    case .hue:         return .hue
    case .saturation:  return .saturation
    case .color:       return .color
    case .luminosity:  return .luminosity
    }
}

private func applyTransform(_ ctx: CGContext, _ t: Transform?) {
    guard let t = t else { return }
    ctx.concatenate(CGAffineTransform(a: t.a, b: t.b, c: t.c, d: t.d, tx: t.e, ty: t.f))
}

// MARK: - SH-4 document-render culling state
//
// Per-paint context for the dirty-rect / viewport cull, installed by `draw(_:)`
// around the Layer-3 document pass only (chrome / overlays / carets draw in
// other passes and are never culled). TASK-LOCAL, as the knockout shape mode is:
// bound for the paint that entered it. It was one variable of the process, and a
// drawing made on another thread meanwhile lost what lay outside this canvas's
// rectangle (a live copy missing in one run of main's tests). No frame, no cull.
private struct CanvasCullFrame {
    let dirtyDoc: CGRect
    /// Inverse of the doc→device CTM captured right after `draw` applies the view
    /// transform. Used to convert an element's local→device matrix (from `ctx.ctm`,
    /// which folds in the backing scale) back into backing-scale-free doc space.
    let docToDeviceInv: CGAffineTransform
}

private enum CanvasCullMode {
    @TaskLocal static var frame: CanvasCullFrame?
}

/// Run `body` with what can not touch `dirtyDoc` left out; nil leaves nothing out.
func withCanvasCull<T>(dirtyDoc: CGRect?, docToDevice: CGAffineTransform, _ body: () throws -> T) rethrows -> T {
    let frame = dirtyDoc.map { CanvasCullFrame(dirtyDoc: $0, docToDeviceInv: docToDevice.inverted()) }
    return try CanvasCullMode.$frame.withValue(frame, operation: body)
}

/// Element kinds safe to cull: simple filled/stroked geometry whose `.bounds`
/// (geometry + half-stroke) is a reliable superset of its ink. Lines (arrowheads
/// past the endpoints), text, textPath, live elements (evaluated / effectful
/// geometry), and containers (group / layer — culled via their children, never
/// as a whole) are drawn unconditionally. "When in doubt, draw it."
private func isCullableLeaf(_ e: Element) -> Bool {
    switch e {
    case .rect, .ellipse, .polyline, .polygon, .path: return true
    default: return false
    }
}

/// The CoreGraphics spelling of a declared `FillRule`. One helper so the
/// mapping is stated once and every interior-painting call site can be
/// grepped by name.
func cgFillRule(_ rule: FillRule) -> CGPathFillRule {
    rule == .evenodd ? .evenOdd : .winding
}

private func setFill(_ ctx: CGContext, _ fill: Fill?) {
    if let fill = fill {
        ctx.setFillColor(cgColor(fill))
    }
}

/// Parse a hex string (#rrggbb) into a CGColor, with optional alpha 0-1.
private func cgColorFromHex(_ hex: String, alpha: Double = 1.0) -> CGColor {
    var s = hex
    if s.hasPrefix("#") { s.removeFirst() }
    guard s.count == 6 else { return CGColor(srgbRed: 0, green: 0, blue: 0, alpha: CGFloat(alpha)) }
    let r = Int(s.prefix(2), radix: 16) ?? 0
    let g = Int(s.dropFirst(2).prefix(2), radix: 16) ?? 0
    let b = Int(s.dropFirst(4).prefix(2), radix: 16) ?? 0
    return CGColor(
        srgbRed: CGFloat(r) / 255, green: CGFloat(g) / 255,
        blue: CGFloat(b) / 255, alpha: CGFloat(alpha)
    )
}

private func polyBBox(_ pts: [(Double, Double)]) -> CGRect {
    if pts.isEmpty { return .zero }
    var (minX, minY) = pts[0]
    var (maxX, maxY) = pts[0]
    for (x, y) in pts.dropFirst() {
        if x < minX { minX = x }
        if x > maxX { maxX = x }
        if y < minY { minY = y }
        if y > maxY { maxY = y }
    }
    return CGRect(x: minX, y: minY, width: maxX - minX, height: maxY - minY)
}

/// Build a CGGradient from a Gradient value, or nil if not renderable
/// (freeform, or fewer than 2 stops).
private func makeCGGradient(_ g: Gradient, opacity: Double = 1, opaque: Bool = false) -> CGGradient? {
    if g.type == .freeform || g.stops.count < 2 { return nil }
    var colors: [CGColor] = []
    var locs: [CGFloat] = []
    for stop in g.stops {
        colors.append(cgColorFromHex(stop.color, alpha: opaque || _knockoutShapeOpaque ? 1 : stop.opacity / 100.0 * opacity))
        locs.append(CGFloat(stop.location / 100.0))
    }
    let cs = CGColorSpaceCreateDeviceRGB()
    return CGGradient(colorsSpace: cs, colors: colors as CFArray, locations: locs)
}

/// Fill the current path with a Gradient. Saves and restores ctx state.
/// The path is clipped (consumed) by this call — the caller must
/// re-add the path if a subsequent stroke is needed.
///
/// The clip carries the path's DECLARED fill rule: a gradient paints
/// only where the rule says the path is inside, so an even-odd path
/// keeps its holes instead of having them flooded. `ctx.clip()` without
/// a rule means winding, which is why this argument is not optional.
private func fillCurrentPathWithGradient(_ ctx: CGContext, _ g: Gradient, _ bbox: CGRect,
                                         _ fillRule: FillRule, opacity: Double) {
    guard makeCGGradient(g) != nil else { return }
    ctx.saveGState()
    defer { ctx.restoreGState() }
    ctx.clip(using: cgFillRule(fillRule))
    // A PDF draws a gradient's colours and not how it fades, so there it is drawn
    // whole, through a picture of that.
    if _printedPage != nil, opacity < 1 || g.stops.contains(where: { $0.opacity < 100 }) {
        clip(ctx, toAlphaOf: { drawGradient($0, g, bbox, opacity: opacity) })
        drawGradient(ctx, g, bbox, opacity: 1, opaque: true)
    } else {
        drawGradient(ctx, g, bbox, opacity: opacity)
    }
}

/// Draw a gradient laid out on `bbox` wherever the context lets it. One that
/// repeats or reflects has its stops said again as far as the clip shows.
private func drawGradient(_ ctx: CGContext, _ g: Gradient, _ bbox: CGRect, opacity: Double, opaque: Bool = false) {
    func made(_ stops: [GradientStop]) -> CGGradient? { makeCGGradient(g.with(stops: stops), opacity: opacity, opaque: opaque) }
    func seen() -> [(x: Double, y: Double)] {
        let box = ctx.boundingBoxOfClipPath
        guard g.spreadMethod != .pad, !box.isNull, !box.isInfinite else { return [] }
        return [(box.minX, box.minY), (box.maxX, box.minY), (box.maxX, box.maxY), (box.minX, box.maxY)]
    }
    switch g.type {
    case .linear:
        let rad = g.angle * (Double.pi / 180)
        let halfDiag = sqrt(bbox.width * bbox.width + bbox.height * bbox.height) / 2
        let cx = bbox.midX, cy = bbox.midY
        let dx = cos(rad) * halfDiag
        let dy = -sin(rad) * halfDiag  // canvas y is down
        let line = saidAgain(g.stops, g.spreadMethod, from: (cx - dx, cy - dy), to: (cx + dx, cy + dy), seen: seen())
        guard let cgGradient = made(line.stops) else { return }
        ctx.drawLinearGradient(
            cgGradient,
            start: CGPoint(x: line.from.x, y: line.from.y),
            end: CGPoint(x: line.to.x, y: line.to.y),
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
    case .radial:
        let place = g.place(on: (bbox.minX, bbox.minY, bbox.width, bbox.height))
        let (center, focus, frame) = place.circle
        ctx.saveGState()
        defer { ctx.restoreGState() }
        // An oval is a circle in its own frame. The clip that is set stays where it is.
        if let m = frame { ctx.concatenate(CGAffineTransform(a: m.a, b: m.b, c: m.c, d: m.d, tx: m.e, ty: m.f)) }
        let circle = saidAgain(g.stops, g.spreadMethod, focus: focus, center: center, radius: place.first, seen: seen())
        guard let cgGradient = made(circle.stops) else { return }
        ctx.drawRadialGradient(
            cgGradient,
            startCenter: CGPoint(x: focus.x, y: focus.y), startRadius: 0,
            endCenter: CGPoint(x: circle.center.x, y: circle.center.y), endRadius: circle.radius,
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
    case .freeform:
        break
    }
}

/// Set the context up for the lines of `stroke`, its opacity in its colour.
///
/// The width is the artist's: a scale on the context scales it. Dashes that are
/// aligned to the corners are lines of their own (DASH_ALIGN.md), so the platform
/// is given none.
private func setStroke(_ ctx: CGContext, _ stroke: Stroke, width: Double, cap: LineCap) {
    ctx.setStrokeColor(cgColor(stroke))
    ctx.setLineWidth(width)
    switch cap {
    case .butt: ctx.setLineCap(.butt)
    case .round: ctx.setLineCap(.round)
    case .square: ctx.setLineCap(.square)
    }
    switch stroke.linejoin {
    case .miter: ctx.setLineJoin(.miter)
    case .round: ctx.setLineJoin(.round)
    case .bevel: ctx.setLineJoin(.bevel)
    }
    ctx.setMiterLimit(CGFloat(stroke.miterLimit))
    if stroke.dashAlignAnchors || stroke.dashPattern.isEmpty {
        ctx.setLineDash(phase: 0, lengths: [])
    } else {
        let sum = stroke.dashPattern.filter { $0.isFinite && $0 > 0 }.reduce(0, +)
        if sum > 0 && stroke.dashOffset.isFinite && stroke.dashOffset != 0 {
            let odd = stroke.dashPattern.count % 2 == 1
            let period = odd ? sum * 2 : sum
            var phase = stroke.dashOffset.truncatingRemainder(dividingBy: period)
            if phase < 0 { phase += period }
            if phase == 0 || phase >= period { phase = 0 }
            let pat = odd ? (stroke.dashPattern + stroke.dashPattern) : stroke.dashPattern
            ctx.setLineDash(phase: CGFloat(phase), lengths: pat.map { CGFloat($0) })
        } else {
            ctx.setLineDash(phase: 0, lengths: stroke.dashPattern.map { CGFloat($0) })
        }
    }
}

/// A line from point to point, and back where it is closed.
private func polyPath(_ points: [(Double, Double)], closed: Bool) -> [PathCommand] {
    points.enumerated().map { i, p in i == 0 ? .moveTo(p.0, p.1) : .lineTo(p.0, p.1) } + (closed ? [.closePath] : [])
}

/// A shape's outline, and what it says about how a stroke on it is drawn.
struct ShapeOutline {
    /// Piece by piece, for what follows it: dashes, a width profile, arrowheads.
    let cmds: [PathCommand]
    /// As it is drawn. An ellipse and a round corner are the platform's own.
    let exact: CGPath
    var rule = FillRule.nonzero
    var widths: [StrokeWidthPoint] = []
    /// Whether it has ends for arrowheads to stand at.
    var hasEnds = false
    /// The box its gradients are laid out on.
    var box = CGRect.zero

    init(_ cmds: [PathCommand], rule: FillRule = .nonzero) {
        let path = CGMutablePath()
        buildCGPath(path, cmds)
        (self.cmds, exact, self.rule) = (cmds, path, rule)
    }

    private init(_ cmds: [PathCommand], exact: CGPath, box: CGRect) {
        (self.cmds, self.exact, self.box) = (cmds, exact, box)
    }

    /// Nil for what is not a shape, and for one with no points.
    init?(_ elem: Element) {
        switch elem {
        case .line(let v):
            self.init([.moveTo(v.x1, v.y1), .lineTo(v.x2, v.y2)])
            (widths, hasEnds) = (v.widthPoints, true)
            let b = elem.bounds
            box = CGRect(x: b.x, y: b.y, width: b.width, height: b.height)
        case .rect(let v):
            let rect = CGRect(x: v.x, y: v.y, width: v.width, height: v.height)
            if v.rx > 0 || v.ry > 0 {
                let rx = min(max(v.rx, 0), v.width / 2), ry = min(max(v.ry, 0), v.height / 2)
                self.init(roundedRectPath(v.x, v.y, v.width, v.height, rx, ry),
                          exact: CGPath(roundedRect: rect, cornerWidth: rx, cornerHeight: ry, transform: nil), box: rect)
            } else {
                self.init(polyPath([(v.x, v.y), (v.x + v.width, v.y), (v.x + v.width, v.y + v.height), (v.x, v.y + v.height)], closed: true),
                          exact: CGPath(rect: rect, transform: nil), box: rect)
            }
        case .ellipse(let v):
            let rect = CGRect(x: v.cx - v.rx, y: v.cy - v.ry, width: v.rx * 2, height: v.ry * 2)
            self.init(ellipsePath(v.cx, v.cy, v.rx, v.ry), exact: CGPath(ellipseIn: rect, transform: nil), box: rect)
        case .polyline(let v):
            guard !v.points.isEmpty else { return nil }
            self.init(polyPath(v.points, closed: false))
            (hasEnds, box) = (true, polyBBox(v.points))
        case .polygon(let v):
            guard !v.points.isEmpty else { return nil }
            self.init(polyPath(v.points, closed: true))
            box = polyBBox(v.points)
        case .path(let v):
            self.init(v.d, rule: v.fillRule)
            (widths, hasEnds) = (v.widthPoints, true)
            let b = elem.bounds
            box = CGRect(x: b.x, y: b.y, width: b.width, height: b.height)
        default:
            return nil
        }
    }
}

private let circleKappa = 0.5522847498307933

/// An ellipse from its right end, one curve to a quarter.
private func ellipsePath(_ cx: Double, _ cy: Double, _ rx: Double, _ ry: Double) -> [PathCommand] {
    let kx = rx * circleKappa, ky = ry * circleKappa
    return [.moveTo(cx + rx, cy),
            .curveTo(x1: cx + rx, y1: cy + ky, x2: cx + kx, y2: cy + ry, x: cx, y: cy + ry),
            .curveTo(x1: cx - kx, y1: cy + ry, x2: cx - rx, y2: cy + ky, x: cx - rx, y: cy),
            .curveTo(x1: cx - rx, y1: cy - ky, x2: cx - kx, y2: cy - ry, x: cx, y: cy - ry),
            .curveTo(x1: cx + kx, y1: cy - ry, x2: cx + rx, y2: cy - ky, x: cx + rx, y: cy),
            .closePath]
}

/// A box with round corners, from the left end of its top side.
private func roundedRectPath(_ x: Double, _ y: Double, _ w: Double, _ h: Double, _ rx: Double, _ ry: Double) -> [PathCommand] {
    let cx = rx * (1 - circleKappa), cy = ry * (1 - circleKappa), (r, b) = (x + w, y + h)
    return [.moveTo(x + rx, y), .lineTo(r - rx, y),
            .curveTo(x1: r - cx, y1: y, x2: r, y2: y + cy, x: r, y: y + ry), .lineTo(r, b - ry),
            .curveTo(x1: r, y1: b - cy, x2: r - cx, y2: b, x: r - rx, y: b), .lineTo(x + rx, b),
            .curveTo(x1: x + cx, y1: b, x2: x, y2: b - cy, x: x, y: b - ry), .lineTo(x, y + ry),
            .curveTo(x1: x, y1: y + cy, x2: x + cx, y2: y, x: x + rx, y: y), .closePath]
}

/// One shape in its own paint: its fill, then its stroke. `brushed` draws the
/// stroke in its place, where it can, and says whether it did.
func drawShape(_ ctx: CGContext, _ shape: ShapeOutline, fill: Fill?, stroke: Stroke?,
               fillGradient: Gradient? = nil, strokeGradient: Gradient? = nil,
               brushed: (CGContext, Stroke) -> Bool = { _, _ in false }) {
    ctx.beginPath()
    if let g = fillGradient, makeCGGradient(g) != nil {
        ctx.addPath(shape.exact)
        fillCurrentPathWithGradient(ctx, g, shape.box, shape.rule, opacity: fill?.opacity ?? 1)
    } else if fill != nil {
        setFill(ctx, fill)
        ctx.addPath(shape.exact)
        ctx.fillPath(using: cgFillRule(shape.rule))
    }
    guard let stroke, !brushed(ctx, stroke) else { return }
    drawStroke(ctx, shape, stroke, gradient: strokeGradient.flatMap { makeCGGradient($0) == nil ? nil : $0 })
}

/// A stroke (STROKE.md, How a stroke is drawn): cut short where an arrowhead
/// takes over, then one line, or a line for each aligned dash, or the outline of
/// its width profile; then the arrowheads, in its colour.
private func drawStroke(_ ctx: CGContext, _ shape: ShapeOutline, _ stroke: Stroke, gradient: Gradient?) {
    let back = shape.hasEnds ? arrowSetbacks(stroke) : (start: 0, end: 0)
    let cut = back.start > 0 || back.end > 0 ? ArrowTrim.trimPath(shape.cmds, startSetback: back.start, endSetback: back.end) : nil
    let drawn = cut ?? shape.cmds
    let side = stroke.on(closed: isClosedPath(shape.cmds))
    let width = side == .center ? stroke.width : stroke.width * 2
    let cap = stroke.linecap
    ctx.saveGState()
    // The head covers the end that was cut for it, which is square: what a cap would draw
    // past the cut is kept out. Every other end, and every dash, has its cap.
    let widest = shape.widths.isEmpty ? width : shape.widths.reduce(0) { max($0, 2 * $1.widthLeft, 2 * $1.widthRight) }
    if let cut, cap != .butt, let past = ArrowTrim.pastEnds(cut, width: widest) {
        for (setback, end) in [(back.start, past.start), (back.end, past.end)] where setback > 0 {
            let path = CGMutablePath()
            buildCGPath(path, end)
            ctx.addPath(path)
            ctx.addRect(CGRect(x: -1e6, y: -1e6, width: 2e6, height: 2e6))
            ctx.clip(using: .evenOdd)
        }
    }
    if !shape.widths.isEmpty {
        let outlines: [StrokeOutline]
        if drawn.count == 2, case .moveTo(let x1, let y1) = drawn[0], case .lineTo(let x2, let y2) = drawn[1] {
            outlines = [variableWidthOutlineLine(x1: x1, y1: y1, x2: x2, y2: y2, widthPoints: shape.widths, linecap: cap)]
        } else {
            outlines = variableWidthOutlines(drawn, widthPoints: shape.widths, linecap: cap)
        }
        // One fill for all the pieces: a faded stroke is no darker where two cross.
        let path = CGMutablePath()
        for outline in outlines {
            let poly = flattenOutline(outline, arcSteps: capArcSteps)
            guard !poly.isEmpty else { continue }
            path.addLines(between: poly.map { CGPoint(x: $0.x, y: $0.y) })
            path.closeSubpath()
        }
        if !path.isEmpty {
            ctx.addPath(path)
            if let gradient {
                fillCurrentPathWithGradient(ctx, gradient, shape.box, .nonzero, opacity: stroke.opacity)
            } else {
                ctx.setFillColor(cgColor(stroke))
                ctx.fillPath()
            }
        }
    } else {
        let dashes = stroke.dashAlignAnchors && !stroke.dashPattern.isEmpty
        let expanded = dashes ? DashRenderer.expandDashedStroke(path: drawn, dashArray: stroke.dashPattern, alignAnchors: true).flatMap { $0 } : drawn
        // Row 629: CoreGraphics strokes a zero-length square-cap subpath as a
        // 45-degree rotated diamond instead of an axis-aligned square. Open
        // zero-length square-cap subpaths into tiny horizontal segments so
        // CoreGraphics strokes upright `w × w` squares in the same single pass.
        let (opened, openedChanged): ([PathCommand], Bool) =
            (cap == .square && width > 0 && width.isFinite) ? openZeroLengthSquareSubpaths(expanded, width: width) : (expanded, false)
        let lines: CGPath
        if dashes || cut != nil || openedChanged {
            let path = CGMutablePath()
            buildCGPath(path, opened)
            lines = path
        } else {
            lines = shape.exact
        }
        // On one side: twice as wide, and the other side clipped away.
        switch side {
        case .center: break
        case .inside:
            ctx.addPath(shape.exact)
            ctx.clip(using: cgFillRule(shape.rule))
        case .outside:
            ctx.addPath(shape.exact)
            ctx.addRect(CGRect(x: -1e6, y: -1e6, width: 2e6, height: 2e6))
            ctx.clip(using: .evenOdd)
        }
        setStroke(ctx, stroke, width: width, cap: cap)
        ctx.addPath(lines)
        if let gradient {
            // The outline of the line is new geometry, wound one way all round.
            ctx.replacePathWithStrokedPath()
            fillCurrentPathWithGradient(ctx, gradient, shape.box, .nonzero, opacity: stroke.opacity)
        } else {
            ctx.strokePath()
        }
    }
    ctx.restoreGState()
    if shape.hasEnds {
        let paintFill: ((CGContext) -> Void)? = gradient.map { g in
            { ctx in fillCurrentPathWithGradient(ctx, g, shape.box, .nonzero, opacity: stroke.opacity) }
        }
        drawArrowheads(ctx, shape.cmds, stroke, ink: cgColor(stroke), ground: cgColor(.white, opacity: stroke.opacity), paintFill: paintFill)
    }
}

/// The shape and not its looks: a thin black line on its outline. The spec says a
/// stroke of size 0; one of no width draws nothing here, so it is 1 point wide.
private func drawOutline(_ ctx: CGContext, _ path: CGPath) {
    ctx.setStrokeColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 1))
    ctx.setLineWidth(1.0)
    ctx.setLineCap(.butt)
    ctx.setLineJoin(.miter)
    ctx.addPath(path)
    ctx.strokePath()
}

/// Convert an SVG arc to cubic Bezier curves (W3C SVG F.6).
func arcToBeziers(
    cx0: Double, cy0: Double,
    rx rxIn: Double, ry ryIn: Double, xRotation: Double,
    largeArc: Bool, sweep: Bool,
    x: Double, y: Double
) -> [(Double, Double, Double, Double, Double, Double)] {
    if (cx0 == x && cy0 == y) || (rxIn == 0 && ryIn == 0) { return [] }

    var rx = abs(rxIn)
    var ry = abs(ryIn)
    let phi = xRotation * (Double.pi / 180)
    let cosPhi = cos(phi), sinPhi = sin(phi)

    let dx2 = (cx0 - x) / 2.0, dy2 = (cy0 - y) / 2.0
    let x1p = cosPhi * dx2 + sinPhi * dy2
    let y1p = -sinPhi * dx2 + cosPhi * dy2

    let x1pSq = x1p * x1p, y1pSq = y1p * y1p
    let lam = x1pSq / (rx * rx) + y1pSq / (ry * ry)
    if lam > 1.0 {
        let s = sqrt(lam); rx *= s; ry *= s
    }
    let rxSq = rx * rx, rySq = ry * ry

    let num = max(0.0, rxSq * rySq - rxSq * y1pSq - rySq * x1pSq)
    let den = rxSq * y1pSq + rySq * x1pSq
    var sq = den > 0 ? sqrt(num / den) : 0.0
    if largeArc == sweep { sq = -sq }
    let cxp = sq * rx * y1p / ry
    let cyp = -sq * ry * x1p / rx

    let ccx = cosPhi * cxp - sinPhi * cyp + (cx0 + x) / 2.0
    let ccy = sinPhi * cxp + cosPhi * cyp + (cy0 + y) / 2.0

    func vecAngle(_ ux: Double, _ uy: Double, _ vx: Double, _ vy: Double) -> Double {
        let n = sqrt(ux * ux + uy * uy) * sqrt(vx * vx + vy * vy)
        if n == 0 { return 0 }
        let c = max(-1.0, min(1.0, (ux * vx + uy * vy) / n))
        let a = acos(c)
        return (ux * vy - uy * vx < 0) ? -a : a
    }

    var theta1 = vecAngle(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry)
    var dtheta = vecAngle(
        (x1p - cxp) / rx, (y1p - cyp) / ry,
        (-x1p - cxp) / rx, (-y1p - cyp) / ry)
    if !sweep && dtheta > 0 { dtheta -= 2 * .pi }
    else if sweep && dtheta < 0 { dtheta += 2 * .pi }

    let nSegs = max(1, Int(ceil(abs(dtheta) / (.pi / 2))))
    let segAngle = dtheta / Double(nSegs)
    let alpha = sin(segAngle) * (sqrt(4 + 3 * pow(tan(segAngle / 2), 2)) - 1) / 3

    var curves: [(Double, Double, Double, Double, Double, Double)] = []
    for _ in 0..<nSegs {
        let cosT = cos(theta1), sinT = sin(theta1)
        let cosT2 = cos(theta1 + segAngle), sinT2 = sin(theta1 + segAngle)

        let ex1 = rx * cosT, ey1 = ry * sinT
        let ex2 = rx * cosT2, ey2 = ry * sinT2
        let ddx1 = -rx * sinT, ddy1 = ry * cosT
        let ddx2 = -rx * sinT2, ddy2 = ry * cosT2

        let cp1x = cosPhi * (ex1 + alpha * ddx1) - sinPhi * (ey1 + alpha * ddy1) + ccx
        let cp1y = sinPhi * (ex1 + alpha * ddx1) + cosPhi * (ey1 + alpha * ddy1) + ccy
        let cp2x = cosPhi * (ex2 - alpha * ddx2) - sinPhi * (ey2 - alpha * ddy2) + ccx
        let cp2y = sinPhi * (ex2 - alpha * ddx2) + cosPhi * (ey2 - alpha * ddy2) + ccy
        let epx = cosPhi * ex2 - sinPhi * ey2 + ccx
        let epy = sinPhi * ex2 + cosPhi * ey2 + ccy

        curves.append((cp1x, cp1y, cp2x, cp2y, epx, epy))
        theta1 += segAngle
    }
    return curves
}

private func buildPath(_ ctx: CGContext, _ cmds: [PathCommand]) {
    var lastControl: CGPoint? = nil
    for cmd in cmds {
        switch cmd {
        case .moveTo(let x, let y):
            ctx.move(to: CGPoint(x: x, y: y))
            lastControl = nil
        case .lineTo(let x, let y):
            ctx.addLine(to: CGPoint(x: x, y: y))
            lastControl = nil
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            ctx.addCurve(to: CGPoint(x: x, y: y),
                         control1: CGPoint(x: x1, y: y1),
                         control2: CGPoint(x: x2, y: y2))
            lastControl = CGPoint(x: x2, y: y2)
        case .smoothCurveTo(let x2, let y2, let x, let y):
            let cur = ctx.currentPointOfPath
            let c1: CGPoint
            if let lc = lastControl {
                c1 = CGPoint(x: 2 * cur.x - lc.x, y: 2 * cur.y - lc.y)
            } else {
                c1 = cur
            }
            ctx.addCurve(to: CGPoint(x: x, y: y),
                         control1: c1,
                         control2: CGPoint(x: x2, y: y2))
            lastControl = CGPoint(x: x2, y: y2)
        case .quadTo(let x1, let y1, let x, let y):
            ctx.addQuadCurve(to: CGPoint(x: x, y: y),
                             control: CGPoint(x: x1, y: y1))
            lastControl = CGPoint(x: x1, y: y1)
        case .smoothQuadTo(let x, let y):
            let cur = ctx.currentPointOfPath
            let c1: CGPoint
            if let lc = lastControl {
                c1 = CGPoint(x: 2 * cur.x - lc.x, y: 2 * cur.y - lc.y)
            } else {
                c1 = cur
            }
            ctx.addQuadCurve(to: CGPoint(x: x, y: y), control: c1)
            lastControl = c1
        case .arcTo(let arx, let ary, let rot, let la, let sw, let x, let y):
            let cur = ctx.currentPointOfPath
            let beziers = arcToBeziers(
                cx0: cur.x, cy0: cur.y, rx: arx, ry: ary, xRotation: rot,
                largeArc: la, sweep: sw, x: x, y: y)
            if beziers.isEmpty {
                ctx.addLine(to: CGPoint(x: x, y: y))
            } else {
                for (bx1, by1, bx2, by2, bx, by) in beziers {
                    ctx.addCurve(to: CGPoint(x: bx, y: by),
                                 control1: CGPoint(x: bx1, y: by1),
                                 control2: CGPoint(x: bx2, y: by2))
                }
            }
            lastControl = nil
        case .closePath:
            ctx.closePath()
            lastControl = nil
        }
    }
}

/// Build path commands into a CGMutablePath (for text-on-path flattening).
private func buildCGPath(_ path: CGMutablePath, _ cmds: [PathCommand]) {
    var lastControl: CGPoint? = nil
    for cmd in cmds {
        switch cmd {
        case .moveTo(let x, let y):
            path.move(to: CGPoint(x: x, y: y))
            lastControl = nil
        case .lineTo(let x, let y):
            path.addLine(to: CGPoint(x: x, y: y))
            lastControl = nil
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            path.addCurve(to: CGPoint(x: x, y: y),
                          control1: CGPoint(x: x1, y: y1),
                          control2: CGPoint(x: x2, y: y2))
            lastControl = CGPoint(x: x2, y: y2)
        case .smoothCurveTo(let x2, let y2, let x, let y):
            let cur = path.currentPoint
            let c1: CGPoint
            if let lc = lastControl {
                c1 = CGPoint(x: 2 * cur.x - lc.x, y: 2 * cur.y - lc.y)
            } else {
                c1 = cur
            }
            path.addCurve(to: CGPoint(x: x, y: y),
                          control1: c1,
                          control2: CGPoint(x: x2, y: y2))
            lastControl = CGPoint(x: x2, y: y2)
        case .quadTo(let x1, let y1, let x, let y):
            path.addQuadCurve(to: CGPoint(x: x, y: y),
                              control: CGPoint(x: x1, y: y1))
            lastControl = CGPoint(x: x1, y: y1)
        case .smoothQuadTo(let x, let y):
            let cur = path.currentPoint
            let c1: CGPoint
            if let lc = lastControl {
                c1 = CGPoint(x: 2 * cur.x - lc.x, y: 2 * cur.y - lc.y)
            } else {
                c1 = cur
            }
            path.addQuadCurve(to: CGPoint(x: x, y: y), control: c1)
            lastControl = c1
        case .arcTo(let arx, let ary, let rot, let la, let sw, let x, let y):
            let cur = path.currentPoint
            let beziers = arcToBeziers(
                cx0: cur.x, cy0: cur.y, rx: arx, ry: ary, xRotation: rot,
                largeArc: la, sweep: sw, x: x, y: y)
            if beziers.isEmpty {
                path.addLine(to: CGPoint(x: x, y: y))
            } else {
                for (bx1, by1, bx2, by2, bx, by) in beziers {
                    path.addCurve(to: CGPoint(x: bx, y: by),
                                  control1: CGPoint(x: bx1, y: by1),
                                  control2: CGPoint(x: bx2, y: by2))
                }
            }
            lastControl = nil
        case .closePath:
            path.closeSubpath()
            lastControl = nil
        }
    }
}

/// Open zero-length subpaths that have at least one segment or close into a
/// tiny horizontal segment `[moveTo(x - h, y), lineTo(x + h, y)]` (`h = width * 1e-4`, and no less than 1e-4)
/// so CoreGraphics strokes an upright `w × w` square in the same single stroke
/// pass. Mirrors Rust `painter::open_zero_length_subpaths` for `LineCap::Square`.
private func openZeroLengthSquareSubpaths(_ cmds: [PathCommand], width: Double) -> ([PathCommand], Bool) {
    let eps = 1e-9
    let h = max(width * 1e-4, 1e-4)
    func same(_ a: (Double, Double), _ x: Double, _ y: Double) -> Bool {
        hypot(x - a.0, y - a.1) <= eps
    }
    var out: [PathCommand]? = nil
    var i = 0
    while i < cmds.count {
        guard case .moveTo(let sx, let sy) = cmds[i] else {
            out?.append(cmds[i])
            i += 1
            continue
        }
        let start = (sx, sy)
        let subStart = i
        i += 1
        var hasSeg = false
        var closed = false
        var zero = true
        subpathLoop: while i < cmds.count {
            switch cmds[i] {
            case .moveTo:
                break subpathLoop
            case .closePath:
                hasSeg = true
                closed = true
                i += 1
                break subpathLoop
            case .lineTo(let x, let y), .smoothQuadTo(let x, let y):
                hasSeg = true
                if !same(start, x, y) { zero = false }
                i += 1
            case .quadTo(let x1, let y1, let x, let y):
                hasSeg = true
                if !same(start, x1, y1) || !same(start, x, y) { zero = false }
                i += 1
            case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
                hasSeg = true
                if !same(start, x1, y1) || !same(start, x2, y2) || !same(start, x, y) { zero = false }
                i += 1
            case .smoothCurveTo(let x2, let y2, let x, let y):
                hasSeg = true
                if !same(start, x2, y2) || !same(start, x, y) { zero = false }
                i += 1
            case .arcTo(_, _, _, _, _, let x, let y):
                hasSeg = true
                if !same(start, x, y) { zero = false }
                i += 1
            }
        }
        if closed {
            while i < cmds.count, case .closePath = cmds[i] {
                i += 1
            }
        }
        if hasSeg && zero {
            if out == nil {
                out = Array(cmds[..<subStart])
            }
            out?.append(.moveTo(sx - h, sy))
            out?.append(.lineTo(sx + h, sy))
            if i < cmds.count {
                if case .moveTo = cmds[i] {
                } else {
                    out?.append(.moveTo(sx, sy))
                }
            }
        } else if out != nil {
            out?.append(contentsOf: cmds[subStart..<i])
        }
    }
    if let out {
        return (out, true)
    }
    return (cmds, false)
}

// MARK: - Character-panel attribute parsing (mirrors Rust / OCaml / Python canvas)

/// Parse a CSS length string in "pt". Returns `nil` for empty /
/// unrecognised unit. Accepts the bare number, too.
private func parsePt(_ s: String) -> Double? {
    let t = s.trimmingCharacters(in: .whitespaces)
    if t.isEmpty { return nil }
    let n = t.hasSuffix("pt") ? String(t.dropLast(2)) : t
    return Double(n)
}

/// Parse a CSS length string in "em". Returns `nil` for empty.
private func parseEm(_ s: String) -> Double? {
    let t = s.trimmingCharacters(in: .whitespaces)
    if t.isEmpty { return nil }
    let n = t.hasSuffix("em") ? String(t.dropLast(2)) : t
    return Double(n)
}

/// Parse a percent scale string (e.g. "120"). Empty / unparseable /
/// non-positive / non-finite = 1.0.
private func parseScalePercent(_ s: String) -> Double {
    let t = s.trimmingCharacters(in: .whitespaces)
    if t.isEmpty { return 1.0 }
    guard let v = Double(t), v.isFinite, v > 0 else { return 1.0 }
    return v / 100.0
}

/// Parse a rotation string (degrees). Empty / unparseable = 0.
private func parseRotateDeg(_ s: String) -> Double {
    let t = s.trimmingCharacters(in: .whitespaces)
    if t.isEmpty { return 0.0 }
    return Double(t) ?? 0.0
}

/// Parse Character-panel `baseline_shift` → `(sizeScale, yShift)`.
/// super: shrink 70% + shift up ~35% of fontSize. sub: shrink 70% +
/// shift down ~20%. "Npt": shift up by N pt with full size. Empty:
/// identity. yShift is positive-down (flipped NSView coords).
func parseBaselineShift(_ s: String, fontSize: Double) -> (Double, Double) {
    if s == "super" { return (0.7, -fontSize * 0.35) }
    if s == "sub"   { return (0.7,  fontSize * 0.2)  }
    if let pt = parsePt(s) { return (1.0, -pt) }
    return (1.0, 0.0)
}

// applyTextTransform now lives in TextMeasure.swift as a public
// helper so the per-char width helpers can mirror the canvas
// transform exactly. Same semantics as before.

/// Combined letter-spacing in points for NSAttributedString.Key.kern.
/// Both `letterSpacing` and numeric `kerning` are `Nem`; accumulate
/// into one advance (Canvas lacks per-pair kerning; matches Rust's
/// approximation).
func letterSpacingPx(_ letterSpacing: String, _ kerning: String, fontSize: Double) -> Double {
    let ls = parseEm(letterSpacing) ?? 0.0
    let k  = parseEm(kerning) ?? 0.0
    return (ls + k) * fontSize
}

/// Build an attributed string with CoreText `.kern` and `.ligature = 0` applied
/// only to grapheme clusters where `characterGetsLetterSpacing` is true
/// (row 701 (b)): cursive/joined scripts (Arabic, Syriac, N'Ko, Mandaic,
/// Mongolian, Phags-pa, Hanifi Rohingya) keep their joins and required
/// ligatures intact while Latin/Hebrew/Adlam/spaces receive uniform spacing.
func attributedWithSpacing(
    _ text: String,
    baseAttrs: [NSAttributedString.Key: Any],
    kernPx: Double
) -> NSAttributedString {
    guard kernPx != 0, !text.isEmpty else {
        return NSAttributedString(string: text, attributes: baseAttrs)
    }
    let m = NSMutableAttributedString(string: text, attributes: baseAttrs)
    let spacingAttrs: [NSAttributedString.Key: Any] = [
        .kern: kernPx as NSNumber,
        .ligature: 0,
    ]
    var utf16 = 0
    var runStart: Int? = nil
    for ch in text {
        let len = ch.utf16.count
        if characterGetsLetterSpacing(ch) {
            if runStart == nil { runStart = utf16 }
        } else if let start = runStart {
            m.addAttributes(spacingAttrs, range: NSRange(location: start, length: utf16 - start))
            runStart = nil
        }
        utf16 += len
    }
    if let start = runStart {
        m.addAttributes(spacingAttrs, range: NSRange(location: start, length: utf16 - start))
    }
    return m
}

/// A text laid out as the canvas draws it: the one layout for the drawing, the
/// caret, a press, the box and the places the file gives the lines
/// (TYPE_TOOL.md "Where the lines and the caret are"). A point text's anchor is
/// not in it: `anchored(_:_:)`. Mirrors Rust `layout_as_drawn`.
struct TextAsDrawn {
    /// The words as drawn, in the case the Character panel asks for.
    let content: String
    /// Per-tspan displayed strings (aligned with `v.tspans`), whose joined text is `content`.
    let shown: [String]
    let paragraphs: [ParagraphSegment]
    let layout: TextLayout
    let widths: [Double]
    let measure: (String) -> Double
}

/// The distance from one baseline to the next, for a text drawn at `size`: its
/// `lineHeight` in pt, or Auto, the first paragraph wrapper's
/// `jas:auto-leading` percent of the size, else 120 percent (CHARACTER.md).
func textLeading(_ v: Text, _ size: Double) -> Double {
    parsePt(v.lineHeight) ?? size * (v.tspans.first { $0.jasRole == "paragraph" }?.jasAutoLeading ?? 120) / 100
}

/// Whether a range of a text on one line is moved along it (`dx`) or has a
/// transform of its own. A text of several lines or in a frame keeps its lines,
/// and neither is drawn there (TYPE_TOOL.md). Mirrors Rust `text_runs::is_nudged`.
func isNudged(_ v: Text) -> Bool {
    !v.isAreaText && !v.content.contains("\n") && v.tspans.contains { $0.dx != nil || $0.transform != nil }
}

/// One non-empty range of a single-line moved point text (`dx` or a range's own
/// transform), placed as `drawRangeByRange` draws it. `transform` maps
/// range-local coordinates (baseline at y = 0, y down) into element-relative
/// coordinates (origin at `(v.x, v.y)`). `start` and `end` are WHOLE-TEXT
/// `Character` boundaries from `wholeRangeEdges` (row 719); `letterEdges` maps
/// `cursor - start` to range-local `x`; `pieces` records each drawn piece's
/// `(before, after, x0, x1)` for `movedHitTest` so a continuation part (like an
/// accent starting a new range) is wholly after its letter, matching Rust.
/// Mirrors Rust `text_runs::MovedRange`.
struct MovedRange {
    let start: Int
    let end: Int
    let size: Double
    let transform: Transform
    let edges: [Double]
    let letterEdges: [Double]
    let pieces: [(before: Int, after: Int, x0: Double, x1: Double)]
}

/// Each non-empty range of a nudged single-line point text, in the frame the
/// canvas draws it in (element-relative: add `(v.x, v.y)` for element space).
/// Mirrors Rust `text_runs::moved_ranges`.
func movedRanges(
    _ v: Text,
    measurer: ((String, String, String, Double) -> (String) -> Double)? = nil
) -> [MovedRange] {
    var parts: [(t: Tspan, shown: String, size: Double, dxPx: Double, ws: [Double], width: Double)] = []
    for t in v.tspans where !t.content.isEmpty {
        let size = pieceSize(t, text: v.fontSize)
        let family = t.fontFamily ?? v.fontFamily
        let weight = t.fontWeight ?? v.fontWeight
        let style = t.fontStyle ?? v.fontStyle
        let m = measurer?(family, weight, style, size)
            ?? makeMeasurer(family: family, weight: weight, style: style, size: size)
        let shown = applyTextTransform(t.textTransform ?? v.textTransform, t.fontVariant ?? v.fontVariant, t.content)
        let ws = letterWidths(shown, m)
        let width = ws.reduce(0, +)
        let dxPx = (t.dx ?? 0) * size
        parts.append((t, shown, size, dxPx, ws, width))
    }
    let nonEmptyShown = parts.map(\.shown)
    let whole = nonEmptyShown.joined()
    let rangeEdges = wholeRangeEdges(nonEmptyShown)
    let owners = wholeLetterOwners(whole)
    let total = parts.reduce(0.0) { $0 + $1.dxPx + $1.width * ownScale($1.t).h }
    var penX = v.anchorShift(total)
    var scalarPos = 0
    var out: [MovedRange] = []
    out.reserveCapacity(parts.count)
    for (idx, part) in parts.enumerated() {
        let start = rangeEdges[idx]
        let end = rangeEdges[idx + 1]
        penX += part.dxPx
        let baselineY = 0.8 * v.fontSize + pieceDown(part.t, text: v.fontSize, lineDown: 0)
        let scale = ownScale(part.t)
        var tr = Transform.translate(penX, baselineY)
        if let own = part.t.transform { tr = tr.multiply(own) }
        tr = tr.multiply(Transform(a: scale.h, b: 0, c: 0, d: scale.v, e: 0, f: 0))
        if let deg = part.t.rotate, deg != 0 {
            let rad = deg * (Double.pi / 180)
            let s = sin(rad), c = cos(rad)
            tr = tr.multiply(Transform(a: c, b: s, c: -s, d: c, e: 0, f: 0))
        }
        var edges: [Double] = [0]
        edges.reserveCapacity(part.ws.count + 1)
        var acc = 0.0
        for w in part.ws { acc += w; edges.append(acc) }

        var pieces: [(before: Int, after: Int, x0: Double, x1: Double)] = []
        pieces.reserveCapacity(part.ws.count)
        var letterStartX = Array(repeating: acc, count: max(0, end - start) + 1)
        var k = 0
        for ch in part.shown {
            let x0 = edges[k], x1 = edges[k + 1]
            let owner = scalarPos < owners.count ? owners[scalarPos] : end
            let after = owner + 1
            // A part that continues a letter from an earlier range (owner < start)
            // sits wholly after that letter (`before == after`), mirroring Rust
            // `text_runs::moved_hit_test`.
            let before = owner < start ? after : owner
            pieces.append((before: before, after: after, x0: x0, x1: x1))
            if owner >= start && owner < end { letterStartX[owner - start] = x0 }
            scalarPos += ch.unicodeScalars.count
            k += 1
        }
        letterStartX[max(0, end - start)] = acc
        out.append(MovedRange(
            start: start, end: end, size: part.size, transform: tr,
            edges: edges, letterEdges: letterStartX, pieces: pieces
        ))
        penX += part.width * scale.h
    }
    return out
}

/// The caret segment `(top, bottom)` in `v`'s own frame for a nudged text.
/// Mirrors Rust `text_runs::moved_caret`.
func movedCaret(_ v: Text, _ ranges: [MovedRange], _ cursor: Int) -> (top: (Double, Double), bottom: (Double, Double)) {
    guard let last = ranges.last else {
        return ((v.x, v.y), (v.x, v.y + v.fontSize))
    }
    let r: MovedRange
    let lx: Double
    if let found = ranges.first(where: { $0.start <= cursor && cursor < $0.end }) {
        r = found
        lx = found.letterEdges[cursor - found.start]
    } else {
        r = last
        lx = last.letterEdges.last ?? 0
    }
    let (tx, ty) = r.transform.applyPoint(lx, -0.8 * r.size)
    let (bx, by) = r.transform.applyPoint(lx, 0.2 * r.size)
    return ((v.x + tx, v.y + ty), (v.x + bx, v.y + by))
}

/// Map a point `(x, y)` in `v`'s own frame to a whole-text letter cursor index
/// for a nudged text. Mirrors Rust `text_runs::moved_hit_test`.
func movedHitTest(_ v: Text, _ ranges: [MovedRange], _ x: Double, _ y: Double) -> Int {
    guard !ranges.isEmpty else { return 0 }
    let px = x - v.x, py = y - v.y
    var bestDist = Double.infinity
    var bestIdx = 0
    for r in ranges {
        let y0 = -0.8 * r.size, y1 = 0.2 * r.size
        let inv = r.transform.inverse()
        for piece in r.pieces {
            let loX = min(piece.x0, piece.x1), hiX = max(piece.x0, piece.x1)
            let dist: Double
            let idx: Int
            if let inv {
                let (lx, ly) = inv.applyPoint(px, py)
                let cx = min(max(lx, loX), hiX)
                let cy = min(max(ly, y0), y1)
                let (wx, wy) = r.transform.applyPoint(cx, cy)
                dist = hypot(px - wx, py - wy)
                idx = lx < (piece.x0 + piece.x1) * 0.5 ? piece.before : piece.after
            } else {
                let (wx, wy) = r.transform.applyPoint((piece.x0 + piece.x1) * 0.5, (y0 + y1) * 0.5)
                dist = hypot(px - wx, py - wy)
                idx = piece.before
            }
            if dist < bestDist || (dist == 0 && bestDist == 0) {
                bestDist = dist
                bestIdx = idx
            }
        }
    }
    return bestIdx
}

/// `cased: false` lays out the words as they are in the document. A `measurer`
/// other than the machine's fonts is for what does not ask how wide a line is.
func textAsDrawn(_ v: Text, cased: Bool = true, measurer: ((String) -> Double)? = nil) -> TextAsDrawn {
    let (sizeScale, yShift) = parseBaselineShift(v.baselineShift, fontSize: v.fontSize)
    let effectiveFs = v.fontSize * sizeScale
    let measure = measurer ?? makeMeasurer(family: v.fontFamily, weight: v.fontWeight,
                                           style: v.fontStyle, size: effectiveFs)
    // text_transform / font_variant: uppercase or lowercase each tspan before
    // layout (small-caps renders as uppercase for now). Counting `shown` keeps
    // paragraph and tspan boundaries aligned even when a case transform changes
    // the character count (e.g. "ß" -> "SS").
    let shown = v.tspans.map { t in
        cased ? applyTextTransform(t.textTransform ?? v.textTransform, t.fontVariant ?? v.fontVariant, t.content) : t.content
    }
    let content = shown.joined()
    // The paragraph wrappers' indents, spaces and alignment; none is one
    // default paragraph.
    let paragraphs = buildParagraphSegments(tspans: v.tspans, content: content, isArea: v.isAreaText, shown: shown)
    // Each character in its own tspan's font, as it is drawn.
    let widths = measurer != nil ? [] : textPerCharWidths(
        v.tspans, element: v, sizeScale: sizeScale, cased: cased,
        spacing: letterSpacingPx(v.letterSpacing, "", fontSize: effectiveFs),
        kerning: letterSpacingPx("", v.kerning, fontSize: effectiveFs))
    var layout = layoutTextWithParagraphs(content, maxWidth: v.isAreaText ? v.width : 0, fontSize: textLeading(v, effectiveFs),
                                          paragraphs: paragraphs, measure: measure, perCharWidths: measurer != nil ? nil : widths)
    // Every baseline is 0.8 of the element's own size under its line's top,
    // whatever the leading, moved by the baseline shift. The layout knows one
    // number, the leading, and sets the first line by that. Each line's and
    // glyph's `top` shifts with the letters so hit-testing and selection
    // highlights match the drawn glyphs.
    let topShift = 0.8 * v.fontSize * (1.0 - sizeScale) + yShift
    for i in layout.lines.indices {
        layout.lines[i].baselineY = layout.lines[i].top + 0.8 * v.fontSize + yShift
        layout.lines[i].top += topShift
    }
    for i in layout.glyphs.indices {
        layout.glyphs[i].baselineY = layout.glyphs[i].top + 0.8 * v.fontSize + yShift
        layout.glyphs[i].top += topShift
    }
    if isNudged(v), !layout.lines.isEmpty {
        let rangeEdges = wholeRangeEdges(shown)
        var cumDx = 0.0
        let gs = layout.lines[0].glyphStart..<layout.lines[0].glyphEnd
        for (i, (t, text)) in zip(v.tspans, shown).enumerated() where !text.isEmpty {
            let from = rangeEdges[i], to = rangeEdges[i + 1]
            cumDx += (t.dx ?? 0) * pieceSize(t, text: v.fontSize)
            if cumDx != 0 {
                for g in gs where layout.glyphs[g].idx >= from && layout.glyphs[g].idx < to {
                    layout.glyphs[g].x += cumDx
                    layout.glyphs[g].right += cumDx
                }
            }
        }
        if let last = gs.last { layout.lines[0].width = layout.glyphs[last].right }
    }
    return TextAsDrawn(content: content, shown: shown, paragraphs: paragraphs, layout: layout, widths: widths, measure: measure)
}

/// The range that holds the last letter of a line whose letters end at `lineEnd`. A
/// line may end just where a range does, and is still of that range. `edges` are
/// `wholeRangeEdges`.
func rangeOfLineEnd(_ edges: [Int], _ lineEnd: Int) -> Int? {
    edges.dropFirst().firstIndex { lineEnd <= $0 }.map { $0 - 1 }
}

/// Row 719: build the per-line `NSAttributedString` for a multi-tspan / styled
/// text by slicing `shown` in **Unicode scalars** (never per-tspan `Character`
/// counts) against `lineScalarRange`. A combining mark that opens a styled
/// tspan keeps its own face/color without clipping trailing characters, and
/// when `kernPx != 0`, `.kern` is applied once per whole-text `Character`
/// (matching Rust and Python: 3 spacings on `xe` + bold `\u{0301}a`, whereas
/// Chrome 159 breaks shaping at the font-weight change and adds 4). `kernPx` and
/// `kerningPx` are the text's tracking and kerning; a letter has those of the range it
/// ends in where that has its own.
func styledLineAttributedString(
    _ v: Text,
    shown: [String],
    lineScalarRange: Range<Int>,
    effectiveFs: Double,
    parentItalicFlag: Bool,
    kernPx: Double,
    kerningPx: Double = 0
) -> NSAttributedString {
    let mutable = NSMutableAttributedString()
    var scalarPos = 0
    var chunkEndsUtf16: [Int] = [], chunkSpacings: [Double] = []
    let lineDown = parseBaselineShift(v.baselineShift, fontSize: v.fontSize).1
    for (t, shownText) in zip(v.tspans, shown) {
        let scalarsInT = Array(shownText.unicodeScalars)
        let tStart = scalarPos
        let tEnd = scalarPos + scalarsInT.count
        scalarPos = tEnd
        let overlapStart = max(lineScalarRange.lowerBound, tStart)
        let overlapEnd = min(lineScalarRange.upperBound, tEnd)
        if overlapStart >= overlapEnd { continue }
        let portion = String(String.UnicodeScalarView(scalarsInT[(overlapStart - tStart)..<(overlapEnd - tStart)]))
        let effFamily = t.fontFamily ?? v.fontFamily
        let effSize = pieceSize(t, text: v.fontSize, drawn: effectiveFs)
        let effItalic = t.fontStyle.map { $0 == "italic" || $0 == "oblique" } ?? parentItalicFlag
        let runColor = letterColor(t.effectiveFill(v.fill))
        var pAttrs = resolveFace(family: effFamily, weight: t.fontWeight ?? v.fontWeight, italic: effItalic, size: effSize).attributes(runColor)
        let down = pieceDown(t, text: v.fontSize, lineDown: lineDown)
        if down != 0 {
            // CoreText's offset is up in TEXT space, which `textMatrix`
            // (d = -1) flips against this y-down canvas: so it is down here.
            pAttrs[.baselineOffset] = down as NSNumber
        }
        mutable.append(NSAttributedString(string: portion, attributes: pAttrs))
        chunkEndsUtf16.append(mutable.length)
        chunkSpacings.append(pieceSpacing(t, size: effSize, tracking: kernPx, kerning: kerningPx))
    }
    if chunkSpacings.contains(where: { $0 != 0 }) {
        var utf16 = 0
        for ch in mutable.string {
            let len = ch.utf16.count
            let endUtf16 = utf16 + len
            let kernPx = chunkEndsUtf16.firstIndex { endUtf16 <= $0 }.map { chunkSpacings[$0] } ?? 0
            if kernPx != 0, characterGetsLetterSpacing(ch) {
                let splitAcrossTspan = chunkEndsUtf16.contains { $0 > utf16 && $0 < endUtf16 }
                if splitAcrossTspan, let lastScalar = ch.unicodeScalars.last {
                    let lastLen = lastScalar.utf16.count
                    mutable.addAttribute(.ligature, value: 0, range: NSRange(location: utf16, length: len))
                    mutable.addAttribute(.kern, value: kernPx as NSNumber, range: NSRange(location: endUtf16 - lastLen, length: lastLen))
                } else {
                    mutable.addAttributes([.kern: kernPx as NSNumber, .ligature: 0], range: NSRange(location: utf16, length: len))
                }
            }
            utf16 += len
        }
    }
    return mutable
}

/// From a point text's `y` to 0.2 of its size under the last of its `lines`, its
/// vertical scale aside.
/// Mirrors Rust `point_text_height`.
func pointTextHeight(_ v: Text, lines: Int) -> Double {
    let (scale, yShift) = parseBaselineShift(v.baselineShift, fontSize: v.fontSize)
    if v.tspans.contains(where: { $0.jasRole == "paragraph" }) {
        // Paragraphs have space between them. No line of a point text wraps, so
        // how wide its letters are changes nothing here.
        return (textAsDrawn(v, measurer: { _ in 0 }).layout.lines.last?.baselineY ?? 0) - yShift + 0.2 * v.fontSize
    }
    return v.fontSize + Double(lines - 1) * textLeading(v, v.fontSize * scale)
}

/// `layout` with each line where the point text's anchor puts it: moved by the
/// anchor's share of the width its letters have. Mirrors Rust `anchored`.
func anchored(_ v: Text, _ layout: TextLayout) -> TextLayout {
    var layout = layout
    let nudged = isNudged(v)
    for i in layout.lines.indices {
        let glyphs = layout.lines[i].glyphStart..<layout.lines[i].glyphEnd
        guard let first = glyphs.first, let last = glyphs.last else { continue }
        let span = nudged ? layout.glyphs[last].right : layout.glyphs[last].right - layout.glyphs[first].x
        let shift = v.anchorShift(span)
        for g in glyphs { layout.glyphs[g].x += shift; layout.glyphs[g].right += shift }
        layout.lines[i].width += shift
    }
    return layout
}

/// The horizontal and vertical scale the canvas draws a text's letters with,
/// about the text's own corner.
func letterScale(_ v: Text) -> (h: Double, v: Double) { (parseScalePercent(v.horizontalScale), parseScalePercent(v.verticalScale)) }

/// A point text's box in points from its own corner, where something moves its
/// letters from where a plain line of them would be. `nil` where nothing does,
/// and the widest line measured whole is the box. Mirrors Rust
/// `moved_letters_box`.
func movedLettersBox(_ v: Text) -> (left: Double, top: Double, width: Double, height: Double)? {
    if isNudged(v) {
        let ranges = movedRanges(v)
        guard !ranges.isEmpty else { return (0, 0, 0, v.fontSize) }
        var minX = Double.infinity, minY = Double.infinity, maxX = -Double.infinity, maxY = -Double.infinity
        for r in ranges {
            let w = r.edges.last ?? 0
            for (lx, ly) in [(0.0, -0.8 * r.size), (w, -0.8 * r.size), (0.0, 0.2 * r.size), (w, 0.2 * r.size)] {
                let (px, py) = r.transform.applyPoint(lx, ly)
                minX = min(minX, px); minY = min(minY, py)
                maxX = max(maxX, px); maxY = max(maxY, py)
            }
        }
        return (minX, minY, maxX - minX, maxY - minY)
    }
    let plain = [v.letterSpacing, v.kerning, v.horizontalScale, v.verticalScale, v.baselineShift, v.textTransform, v.fontVariant].allSatisfy(\.isEmpty)
    let hasPara = v.tspans.contains(where: { $0.jasRole == "paragraph" })
    if plain, v.renderIsFlat, !hasPara { return nil }
    let drawn = textAsDrawn(v)
    let layout = anchored(v, drawn.layout), scale = letterScale(v)
    var left = Double.infinity, right = -Double.infinity
    for (i, l) in layout.lines.enumerated() {
        let from = layout.lineX(i)
        left = min(left, from)
        right = max(right, l.glyphStart < l.glyphEnd ? layout.glyphs[l.glyphEnd - 1].right : from)
    }
    if hasPara {
        for sp in listMarkerParagraphs(lines: layout.lines, segs: drawn.paragraphs) where !(sp.style ?? "").isEmpty {
            left = min(left, sp.leftIndent)
            right = max(right, sp.leftIndent)
        }
    }
    let (sizeScale, yShift) = parseBaselineShift(v.baselineShift, fontSize: v.fontSize)
    let topShift = 0.8 * v.fontSize * (1.0 - sizeScale) + yShift
    return (left * scale.h, topShift * scale.v, (right - left) * scale.h, pointTextHeight(v, lines: layout.lines.count) * scale.v)
}

/// Where the caret is drawn in the text's own frame: its top and bottom points.
/// Mirrors Rust `TypeTool::caret`.
func caretLine(_ v: Text, _ layout: TextLayout, _ insertion: Int) -> (top: (Double, Double), bottom: (Double, Double)) {
    let drawnPos = CaseMap(text: v).toDrawn(insertion)
    if isNudged(v) {
        return movedCaret(v, movedRanges(v), drawnPos)
    }
    let (x, baseline, _) = layout.cursorXY(drawnPos)
    let size = v.fontSize * parseBaselineShift(v.baselineShift, fontSize: v.fontSize).0, scale = letterScale(v)
    let cx = v.x + x * scale.h
    return ((cx, v.y + (baseline - 0.8 * size) * scale.v), (cx, v.y + (baseline + 0.2 * size) * scale.v))
}

/// How the mask subtree's rendered alpha is applied to the element.
/// Selected by ``maskPlan`` from the mask's ``clip`` and ``invert``
/// fields; consumed by ``drawElementWithMask``. Mirrors the Rust
/// renderer's ``MaskPlan`` enum in
/// ``jas_dioxus/src/canvas/render.rs``.
internal enum MaskPlan: Equatable {
    /// Element clipped to the mask shape. ``.destinationIn`` applied
    /// across the whole transparency layer. `clip: true,
    /// invert: false`.
    case clipIn
    /// Element clipped to the *inverse* of the mask shape.
    /// ``.destinationOut`` across the whole transparency layer.
    /// Covers both `clip: true, invert: true` and — for alpha-based
    /// masks — `clip: false, invert: true`, which collapse to the
    /// same output (`E * (1 - M)` everywhere) since the mask's
    /// "outside" region contributes zero alpha either way.
    case clipOut
    /// `clip: false, invert: false`: element stays at full alpha
    /// outside the mask subtree's bounding box; ``.destinationIn``
    /// with the mask applies only inside the bbox via a clipped
    /// transparency layer. OPACITY.md §Rendering.
    case revealOutsideBbox
}

/// Pick a ``MaskPlan`` for the mask, or ``nil`` when the mask is
/// inactive (``disabled: true``).
internal func maskPlan(_ mask: Mask) -> MaskPlan? {
    if mask.disabled { return nil }
    switch (mask.clip, mask.invert) {
    case (true, false): return .clipIn
    case (true, true): return .clipOut
    // Alpha-based masks can't distinguish `clip: false,
    // invert: true` from `clip: true, invert: true` (both yield
    // `E * (1 - M)` when the mask's outside-region alpha is 0),
    // so route them through the same composite.
    case (false, true): return .clipOut
    case (false, false): return .revealOutsideBbox
    }
}

/// Return the transform that should be applied when rendering the
/// mask's subtree on top of the ancestor coord system. Track C
/// phase 3, OPACITY.md §Document model:
///
/// - ``linked: true``  — mask inherits the element's transform
///   (mask follows the element).
/// - ``linked: false`` — mask uses ``unlinkTransform`` (the
///   element's transform captured at unlink time, frozen so the
///   mask stays fixed under subsequent element edits).
///
/// Returns ``nil`` when the picked transform is absent (identity
/// case) so the caller can skip the ``applyTransform`` call.
internal func effectiveMaskTransform(_ mask: Mask, _ elem: Element) -> Transform? {
    mask.linked ? elem.transform : mask.unlinkTransform
}

/// Opacity fetched from any Element case. (The Geometry module
/// already exposes ``blendMode`` / ``mask``; a renderer-local
/// ``elementOpacity`` keeps this ad-hoc without growing the
/// cross-app API surface — only the mask composite path needs it.)
private func elementOpacity(_ e: Element) -> Double {
    switch e {
    case .line(let v): return v.opacity
    case .rect(let v): return v.opacity
    case .ellipse(let v): return v.opacity
    case .polyline(let v): return v.opacity
    case .polygon(let v): return v.opacity
    case .path(let v): return v.opacity
    case .text(let v): return v.opacity
    case .textPath(let v): return v.opacity
    case .group(let v): return v.opacity
    case .layer(let v): return v.opacity
    case .live(let v): return v.opacity
    }
}

/// Composite the mask subtree against the element body under ``op``, by way
/// of an ISOLATED artwork layer. The ONE carrier for all three mask arms —
/// the Swift counterpart of jas_dioxus's ``apply_mask_artwork``
/// (``jas_dioxus/src/canvas/render.rs``).
///
/// ⛔⛔ IT EXISTS BECAUSE TWO OF THE THREE ARMS DID NOTHING AT ALL IN THE
/// SHIPPED RENDERER. ``clipIn`` and ``clipOut`` set ``.destinationIn`` /
/// ``.destinationOut`` on the context and then called ``drawElement``, whose
/// ``drawElementBody`` sets the blend mode from the element's OWN mode as one
/// of its first acts — **the operation was clobbered before a single pixel
/// landed**, so the artwork painted itself over the body instead of
/// compositing against it. MEASURED 2026-08-31, both arms: `########........`
/// where the laws say `####............` (clipIn) and `....####........`
/// (clipOut). The identical defect jas_dioxus repaired on 2026-08-30; the
/// reveal arm got the repair here in PR #65 because that row needed it, and
/// these two siblings kept it until MaskCompositeIsolationTests went red.
///
/// The isolation is what A6 §3.2's mask bracket requires anyway: the subtree
/// renders on a fresh transparent surface at alpha 1.0 and normal blend, and
/// ``op`` is set at BEGIN time, where CoreGraphics applies it to the layer's
/// composite-back rather than to the artwork's own primitives. The
/// composite-back covers the whole clip region, not merely where the artwork
/// drew — which is why a gap in the artwork erases the body beneath it.
///
/// 🔑 ONE CARRIER, THREE CALL SITES, ON PURPOSE. jas_dioxus's 08/30 repair
/// left two BYTE-IDENTICAL inline blocks, and a first-occurrence mutation
/// anchor then landed on the unreachable one and reported the reachable arm
/// unkillable. Arms that differ only in an argument should differ only in an
/// argument.
///
/// Composite the mask subtree against the element body under ``op``. When
/// `luminance` is true (`clipIn` / `LuminanceClipIn` per ratified A6,
/// `painter/mod.rs:116-118`), the mask is rendered into an isolated offscreen
/// bitmap whose alpha channel is promoted to ITU-R BT.601 luminance-weighted
/// alpha (`A' = A * (0.299R + 0.587G + 0.114B) / 255`, PDF §11 / OPACITY.md
/// §Rendering). When `luminance` is false (`clipOut` / `revealOutsideBbox`),
/// raw alpha is composited directly.
private func compositeMaskArtwork(
    _ ctx: CGContext,
    _ mask: Mask,
    op: CGBlendMode,
    luminance: Bool
) {
    if luminance {
        let ctm = ctx.ctm
        let det = ctm.a * ctm.d - ctm.b * ctm.c
        let userClip = ctx.boundingBoxOfClipPath
        if abs(det) > 1e-12, !userClip.isEmpty, !userClip.isInfinite {
            var devRect = userClip.applying(ctm).standardized.integral
            if ctx.width > 0 && ctx.height > 0 {
                devRect = devRect.intersection(CGRect(x: 0, y: 0, width: ctx.width, height: ctx.height)).integral
            }
            let w = Int(devRect.width), h = Int(devRect.height)
            if ctx.width > 0 && ctx.height > 0 && (w <= 0 || h <= 0) {
                return
            }
            if w > 0, h > 0, w <= 8192, h <= 8192,
               let space = CGColorSpace(name: CGColorSpace.sRGB) ?? Optional(CGColorSpaceCreateDeviceRGB()),
               let off = CGContext(
                   data: nil, width: w, height: h,
                   bitsPerComponent: 8, bytesPerRow: w * 4,
                   space: space,
                   bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
               ),
               let buf = off.data?.assumingMemoryBound(to: UInt8.self)
            {
                off.translateBy(x: -devRect.minX, y: -devRect.minY)
                off.concatenate(ctm)
                drawElement(off, mask.subtreeElement)
                // Premultiplied RGBA: R_pm = R*A/255, so 0.299*R_pm + 0.587*G_pm + 0.114*B_pm
                // equals A * (0.299*R + 0.587*G + 0.114*B) / 255 directly.
                for i in 0..<(w * h) {
                    let o = i * 4
                    let a = Int(buf[o + 3])
                    if a == 0 { continue }
                    let r = 0.299 * Double(buf[o])
                    let g = 0.587 * Double(buf[o + 1])
                    let b = 0.114 * Double(buf[o + 2])
                    let l = Int((r + g + b).rounded())
                    let clamped = min(max(l, 0), a)
                    let lum = UInt8(clamped)
                    buf[o] = lum
                    buf[o + 1] = lum
                    buf[o + 2] = lum
                    buf[o + 3] = lum
                }
                if let img = off.makeImage() {
                    ctx.saveGState()
                    ctx.setBlendMode(op)
                    ctx.setAlpha(1.0)
                    ctx.concatenate(ctm.inverted())
                    ctx.draw(img, in: devRect)
                    ctx.restoreGState()
                    return
                }
            }
        }
    }
    ctx.setBlendMode(op)
    let clipBox = ctx.boundingBoxOfClipPath
    if !clipBox.isEmpty && !clipBox.isInfinite {
        beginLayer(ctx, in: clipBox)
    } else {
        beginLayer(ctx)
    }
    ctx.setBlendMode(.normal)
    ctx.setAlpha(1.0)
    drawElement(ctx, mask.subtreeElement)
    ctx.endTransparencyLayer()
}

/// Render an element's opacity mask via a CoreGraphics transparency
/// layer. The element body is drawn on a transparent layer; the
/// mask subtree is then composited on top according to ``plan``.
/// The layer is finally merged back into the parent context with
/// the element's own alpha and blend mode applied once at the
/// composite-back step. OPACITY.md §Rendering.
/// The page being printed, in its own space, or nil on the screen. Each thread has
/// its own, as it has its own resolver.
private var _printedPage: CGRect? {
    get { Thread.current.threadDictionary["jas.canvas.printedPage"] as? CGRect }
    set { Thread.current.threadDictionary["jas.canvas.printedPage"] = newValue }
}

/// Begin a transparency layer. On a page it is told its colours, or it takes an
/// older space of Apple's that has not the red of the screen.
private func beginLayer(_ ctx: CGContext, in box: CGRect? = nil) {
    let colours = _printedPage == nil ? nil : ["kCGContextColorSpace": CGColorSpace(name: CGColorSpace.sRGB)!] as CFDictionary
    if let box { ctx.beginTransparencyLayer(in: box, auxiliaryInfo: colours) } else { ctx.beginTransparencyLayer(auxiliaryInfo: colours) }
}

/// How many pixels a point the pictures in a PDF have: 288 to the inch.
private let printedPixels = 4.0

/// Draw the drawing on a page of a PDF, whose space the context is in: the walk
/// that draws the canvas, with the layers the page is for (PRINT.md, What is
/// printed).
func drawPrinted(_ ctx: CGContext, _ doc: Document, page: CGRect) {
    _printedPage = page
    defer { _printedPage = nil }
    withCanvasRefResolver(DocResolver(doc)) {
        guard doc.documentSetup.pageKnockoutGroup else {
            if doc.documentSetup.pageIsolatedBlending { beginLayer(ctx) }
            for layer in doc.layers { drawElement(ctx, .layer(layer)) }
            if doc.documentSetup.pageIsolatedBlending { ctx.endTransparencyLayer() }
            return
        }
        // Knocking out is compositing a PDF context does not do, so the page is a
        // picture of it.
        _printedPage = nil
        guard let (pixels, area) = pictureOf(ctx, page: page, draw: { drawKnockoutLayers($0, doc.layers, backdrop: nil) }),
              let image = pixels.makeImage() else { return }
        ctx.draw(image, in: area)
    }
}

/// What `draw` draws on the part of the page that shows, in the space in hand,
/// and that part. Its rows run as an image's do where it is put back.
private func pictureOf(_ ctx: CGContext, page: CGRect, draw: (CGContext) -> Void) -> (CGContext, CGRect)? {
    let toPage = ctx.ctm
    guard abs(toPage.a * toPage.d - toPage.b * toPage.c) > 1e-12 else { return nil }
    let shown = page.intersection(ctx.boundingBoxOfClipPath.applying(toPage))
    let area = (shown.isEmpty || shown.isInfinite ? page : shown).applying(toPage.inverted())
    // As many pixels as the page has there, and no more than a screen can hold.
    let side = { (length: CGFloat, along: CGFloat) in min(max((length * along * printedPixels).rounded(), 1), 8192) }
    let w = side(area.width, hypot(toPage.a, toPage.b)), h = side(area.height, hypot(toPage.c, toPage.d))
    guard let cg = CGContext(data: nil, width: Int(w), height: Int(h), bitsPerComponent: 8, bytesPerRow: Int(w) * 4,
                             space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
    cg.scaleBy(x: w / area.width, y: h / area.height)
    cg.translateBy(x: -area.minX, y: -area.minY)
    draw(cg)
    return (cg, area)
}

/// Clip to what `draw` draws: where that is half there, so is what is drawn next.
private func clip(_ ctx: CGContext, toAlphaOf draw: (CGContext) -> Void) {
    guard let page = _printedPage else { return }
    _printedPage = nil
    defer { _printedPage = page }
    guard let (picture, area) = pictureOf(ctx, page: page, draw: draw), let rgba = picture.data?.assumingMemoryBound(to: UInt8.self) else { return }
    let (w, h) = (picture.width, picture.height)
    var alpha = [UInt8](repeating: 0, count: w * h)
    for i in 0..<(w * h) { alpha[i] = rgba[i * 4 + 3] }
    guard let data = CGDataProvider(data: Data(alpha) as CFData),
          let image = CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 8, bytesPerRow: w, space: CGColorSpaceCreateDeviceGray(),
                              bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue), provider: data, decode: nil,
                              shouldInterpolate: true, intent: .defaultIntent) else { return }
    ctx.clip(to: area, mask: image)
}

private func drawElementWithMask(
    _ ctx: CGContext,
    _ elem: Element,
    _ mask: Mask,
    plan: MaskPlan,
    ancestorVis: Visibility,
    ancestorAlpha: Double = 1.0
) {
    ctx.saveGState()
    let effectiveVis = min(ancestorVis, elem.visibility)
    if effectiveVis == .invisible {
        ctx.restoreGState()
        return
    }
    // The element's own opacity is spent once, on the finished picture, and the
    // parents' goes into each thing it paints (OPACITY.md, the masked element is
    // an isolated layer; A6 §6.2), as in Rust's two painters. Each is spent in
    // one place only: own² and a lost parent were both bugs here once
    // (NestedOpacityTests).
    ctx.setAlpha(CGFloat(elementOpacity(elem)))
    setElementBlend(ctx, blendModeAt(elem, effectiveVis))
    if effectiveVis != .outline, let (x, y, w, h) = paintedBox(elem, _currentRefResolver) {
        if w <= 0 || h <= 0 {
            ctx.restoreGState()
            return
        }
        beginLayer(ctx, in: CGRect(x: x, y: y, width: w, height: h))
    } else {
        beginLayer(ctx)
    }
    // A PDF has no such compositing: there the mask is a picture of what it
    // leaves, and the layer is drawn through it.
    clip(ctx, toAlphaOf: { cg in
        cg.setFillColor(CGColor(gray: 1, alpha: 1))
        cg.fill(cg.boundingBoxOfClipPath)
        applyMask(cg, elem, mask, plan: plan)
    })
    // Inside the layer start from an identity compositing state so
    // the element body / mask subtree don't double-apply the
    // outer alpha / blend.
    ctx.setAlpha(1.0)
    ctx.setBlendMode(.normal)
    drawElementBody(ctx, elem.withCommon(opacity: 1, blendMode: .normal), ancestorVis: ancestorVis,
                    ancestorAlpha: ancestorAlpha)
    ctx.setAlpha(1.0)
    if _printedPage == nil { applyMask(ctx, elem, mask, plan: plan) }
    ctx.endTransparencyLayer()
    ctx.restoreGState()
}

/// Cut what the layer in hand holds down to what `mask` leaves of it.
private func applyMask(_ ctx: CGContext, _ elem: Element, _ mask: Mask, plan: MaskPlan) {
    // Apply the mask's effective transform (per
    // ``effectiveMaskTransform``), then composite the mask subtree
    // against the element body. Track C phase 3.
    ctx.saveGState()
    // ⚖️ THE REVEAL LAW'S BBOX CLIP IS SET HERE, BEFORE THE MASK TRANSFORM
    // GOES ON THE CONTEXT — the ruled A6 §3.3 contract (2026-08-31): the
    // bbox is the axis-aligned bounds OF the transformed mask subtree,
    // computed via ``maskRevealBox`` (the twin of the helper Rust's two mask
    // paths use: the subtree's own transform, then the mask's) and clipped in
    // the frame the law applies in. Setting the rect
    // AFTER the transform clipped `mask_xf · bounds` as a region — under a
    // rotation, a ROTATED rect that made the reveal law a no-op for rect
    // artwork filling its own bounds. Pinned pixel-side by
    // RevealMaskBBoxFrameTests, the twin of jas_dioxus's rotation fixture.
    let revealBBox: BBox? = plan == .revealOutsideBbox
        ? maskRevealBox(mask.subtreeElement.bounds, own: mask.subtreeElement.transform,
                        maskXf: effectiveMaskTransform(mask, elem))
        : nil
    if let (bx, by, bw, bh) = revealBBox, bw > 0, bh > 0 {
        ctx.clip(to: CGRect(x: bx, y: by, width: bw, height: bh))
    }
    applyTransform(ctx, effectiveMaskTransform(mask, elem))
    switch plan {
    case .clipIn:
        // `α_S ← α_S · (A · luma)` over the whole layer (A6 `LuminanceClipIn`).
        compositeMaskArtwork(ctx, mask, op: .destinationIn, luminance: true)
    case .clipOut:
        // `α_S ← α_S · (1 − A)` over the whole layer (A6 `AlphaClipOut`).
        compositeMaskArtwork(ctx, mask, op: .destinationOut, luminance: false)
    case .revealOutsideBbox:
        // `clip: false, invert: false` (A6 `AlphaRevealOutsideBbox`): keep the
        // element body at full alpha outside the mask subtree's bounding box;
        // the bbox clip is already on the context (set above, BEFORE the mask
        // transform), so only the raw-alpha ``.destinationIn`` composite runs
        // here. OPACITY.md §Rendering.
        if let (_, _, bw, bh) = revealBBox, bw > 0, bh > 0 {
            compositeMaskArtwork(ctx, mask, op: .destinationIn, luminance: false)
        }
        // Empty-bbox mask: no clip; element body passes through
        // unmodified (mask has nothing to composite against).
    }
    ctx.restoreGState()
}

/// A scale in the drawing scales its strokes and corners, as the context does of
/// itself (SCALE_TOOL.md, Apply behavior, clause 2).
/// Internal (not private) so Tests/Canvas/PathFillRuleRenderTests.swift can
/// pixel-check the interior-painting branches of the `.path` arm: those fills
/// live inside this function and CGContext state is the only place a winding
/// rule is observable.
func drawElement(_ ctx: CGContext, _ elem: Element, ancestorVis: Visibility = .preview,
                 ancestorAlpha: Double = 1.0) {
    // Opacity mask: when an element carries an active mask,
    // redirect rendering through the mask composite path. The plan
    // encodes which of the three supported composite strategies to
    // use. ``disabled`` / ``linked: false`` fall through to the
    // plain path for now. OPACITY.md §Rendering.
    // A7: a mask does not reduce shape, so shape mode draws the body alone.
    if !_knockoutShapeOpaque, let mask = elem.mask, let plan = maskPlan(mask) {
        drawElementWithMask(ctx, elem, mask, plan: plan, ancestorVis: ancestorVis, ancestorAlpha: ancestorAlpha)
        return
    }
    // A7: nor does a mode or an opacity, so shape mode draws no layer for one.
    let vis = min(ancestorVis, elem.visibility)
    if !_knockoutShapeOpaque, vis != .invisible, isDrawnApart(elem, vis, _currentRefResolver) {
        drawApart(ctx, elem, ancestorVis: ancestorVis, ancestorAlpha: ancestorAlpha)
        return
    }
    drawElementBody(ctx, elem, ancestorVis: ancestorVis, ancestorAlpha: ancestorAlpha)
}

private func drawElementBody(_ ctx: CGContext, _ elem: Element, ancestorVis: Visibility = .preview,
                             ancestorAlpha: Double = 1.0) {
    let effective = min(ancestorVis, elem.visibility)
    if effective == .invisible { return }
    let outline = effective == .outline
    // SH-4 cull: skip cullable leaf elements whose POST-transform doc extent
    // cannot touch the dirty region. `ctx.ctm` here maps this element's parent
    // space → device; compose the element's own transform, then strip the
    // doc→device (backing-scale-carrying) part to land in doc space, where the
    // dirty rect lives. Conservative margin absorbs stroke / miter / AA bleed.
    if let cull = CanvasCullMode.frame, isCullableLeaf(elem) {
        let own: CGAffineTransform = elem.transform.map {
            CGAffineTransform(a: $0.a, b: $0.b, c: $0.c, d: $0.d, tx: $0.e, ty: $0.f)
        } ?? .identity
        let localToDoc = own.concatenating(ctx.ctm).concatenating(cull.docToDeviceInv)
        let maxStrokeW: Double = {
            switch elem {
            case .text(let v):
                return v.tspans.reduce(v.stroke?.width ?? 0) { max($0, $1.effectiveStroke(v.stroke)?.width ?? 0) }
            case .textPath(let v):
                return v.tspans.reduce(v.stroke?.width ?? 0) { max($0, $1.effectiveStroke(v.stroke)?.width ?? 0) }
            default:
                return elem.stroke?.width ?? 0
            }
        }()
        if !CanvasCull.mayDraw(bounds: elem.bounds, strokeWidth: maxStrokeW,
                               localToDoc: localToDoc, dirtyDoc: cull.dirtyDoc) {
            return
        }
    }
    ctx.saveGState()
    // ⚖️ ONE BASE ALPHA, COMPUTED ONCE, MULTIPLYING INTO THE ANCESTORS' PRODUCT
    // — the Swift spelling of jas_dioxus's `base_alpha = parent_alpha *
    // elem.opacity()`. ⛔ It is a THREADED PARAMETER and not a read of the
    // context because CoreGraphics exposes no getter for the current alpha;
    // that absence is why every arm here used to call `setAlpha(v.opacity)`,
    // which REPLACES, so a container's opacity was overwritten by the first
    // descendant that set its own. MEASURED before the repair: a 0.5 child of
    // a 0.5 group rendered at 0.5 where jas_dioxus renders 0.25.
    // `ancestorVis` is threaded the same way for the same reason. Pinned by NestedOpacityTests.
    let baseAlpha = ancestorAlpha * elementOpacity(elem)
    setElementAlpha(ctx, CGFloat(baseAlpha))
    setElementBlend(ctx, blendModeAt(elem, effective))
    switch elem {
    case .line, .rect, .ellipse, .polyline, .polygon, .path:
        applyTransform(ctx, elem.transform)
        guard let shape = ShapeOutline(elem) else { break }
        if outline {
            drawOutline(ctx, shape.exact)
        } else {
            drawShape(ctx, shape, fill: elem.fill, stroke: elem.stroke,
                      fillGradient: elem.fillGradient, strokeGradient: elem.strokeGradient) { ctx, stroke in
                if case .path(let v) = elem, v.strokeBrush != nil { return drawBrushedPath(ctx, v, stroke, box: shape.box) }
                return false
            }
        }

    case .text(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        // Multi-tspan Text renders each tspan with its own effective
        // font (family / size / weight / style) and text-decoration on
        // a shared baseline. Single no-override tspan falls through to
        // the flat fast path below. Mirrors the Rust first pass —
        // per-tspan baseline-shift / rotate / transform / dx and
        // wrapping are follow-ups.
        // Multi-tspan elements (range-applied bold/italic/etc.)
        // share the flat path's wrapping + paragraph layout — the
        // per-line render below weaves tspan-specific font / decoration
        // / baseline-shift attributes into the shared NSAttributedString
        // so a CTLine still does the actual drawing. The previous
        // branch to a segmented drawing ignored maxWidth and emitted a
        // single horizontal run, which dropped wrapping inside an area
        // text box once any range carried an override.
        // Baseline-shift: super/sub shrink the font to 70% and
        // offset the baseline; numeric "Npt" shifts up by N pt
        // without resizing. Empty = identity. Mirrors Rust / Python
        // / OCaml canvas.
        let (sizeScale, lineDown) = parseBaselineShift(v.baselineShift, fontSize: v.fontSize)
        let effectiveFs = v.fontSize * sizeScale
        let color = letterColor(v.fill)
        var attrs = resolveFace(family: v.fontFamily, weight: v.fontWeight,
                                italic: v.fontStyle == "italic" || v.fontStyle == "oblique", size: effectiveFs).attributes(color)
        // letter_spacing (+ numeric kerning): CoreText takes absolute px via
        // NSAttributedString.Key.kern applied selectively to non-joined
        // clusters via `attributedWithSpacing` (row 701 (b)), so Arabic and
        // other cursive scripts keep their joins intact.
        let kernPx = letterSpacingPx(v.letterSpacing, v.kerning, fontSize: effectiveFs)
        ctx.saveGState()
        // H/V scale wraps the whole text draw around the element's
        // (x, y) origin. Character rotation is *per-glyph* (matches
        // SVG's <text rotate="N"> spec and the Character panel's
        // Rotation field): each glyph rotates around its own baseline,
        // leaving the overall layout horizontal.
        let hScale = parseScalePercent(v.horizontalScale)
        let vScale = parseScalePercent(v.verticalScale)
        let rotDeg = parseRotateDeg(v.rotate)
        let rotRad = rotDeg * (Double.pi / 180)
        let needsScale = (hScale != 1.0 || vScale != 1.0)
        if needsScale {
            ctx.translateBy(x: v.x, y: v.y)
            ctx.scaleBy(x: hScale, y: vScale)
            ctx.translateBy(x: -v.x, y: -v.y)
        }
        // Both point and area text are rendered as one CTLine per visual
        // line in the NSView's flipped coordinate system. The element's
        // (x, y) is the *top* of the layout box; the baseline is
        // `y + 0.8 * fontSize` (the same ascent the editor uses).
        ctx.textMatrix = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: 0)
        // On one line only: a text of several keeps them, and neither is drawn there.
        if isNudged(v) {
            drawRangeByRange(ctx, v, color)
            ctx.restoreGState()
            break
        }
        let drawn = textAsDrawn(v)
        let (measure, drawContent, perCharW) = (drawn.measure, drawn.content, drawn.widths)
        let (pSegs, lay) = (drawn.paragraphs, drawn.layout)
        let chars = Array(drawContent)
        let letterScalarStarts = wholeLetterScalarStarts(drawContent)
        let letterOwners = wholeLetterOwners(drawContent)
        let rangeEdges = wholeRangeEdges(drawn.shown)
        let parentItalicFlag = v.fontStyle == "italic" || v.fontStyle == "oblique"
        let hasTspanStroke = v.tspans.contains { $0.stroke != nil }
        let shapedBegins: [Bool]? = (rotRad != 0.0 || v.tspans.contains { ($0.rotate ?? 0) != 0 }) ? {
            var flags = Array(repeating: false, count: chars.count)
            for (i, (t, shownText)) in zip(v.tspans, drawn.shown).enumerated() {
                let fm = RangeFace(t, of: v, sizeScale: sizeScale).measurer()
                let baseIdx = rangeEdges[i]
                for (k, _) in shapedLetters(shownText, fm) where baseIdx + k < flags.count {
                    flags[baseIdx + k] = true
                }
            }
            return flags
        }() : nil
        let apart = v.tspans.contains { !$0.content.isEmpty && standsAlone($0) }
        for line in lay.lines {
            let segChars = chars[line.start..<line.end]
            let segStr = String(segChars)
            let baselineY = v.y + line.baselineY
            // Per-line x shift comes from the first glyph's x, which
            // the paragraph-aware layout already shifted by
            // leftIndent + firstLineIndent + alignment.
            let lineXShift: Double = (line.glyphStart < lay.glyphs.count)
                ? lay.glyphs[line.glyphStart].x : 0.0
            let layoutLineX = v.x + lineXShift
            let lineScalarStart = letterScalarStarts[min(line.start, letterScalarStarts.count - 1)]
            let lineScalarEnd = letterScalarStarts[min(line.end, letterScalarStarts.count - 1)]
            // Build the per-line attributed string. Single-tspan with
            // no overrides → reuse element-level `attrs`. Multi-tspan or
            // any override → slice tspans by Unicode scalars (row 719) so a
            // cross-tspan combining mark keeps its own face/color without
            // clipping the end of the line, and apply `.kern` once per whole
            // letter (3 spacings on `xe` + bold `\u{0301}a`, matching Rust
            // and Python; Chrome 159 breaks shaping at the font change and
            // adds 4).
            let lineStr: NSAttributedString = {
                // `renderIsFlat` allows any number of empty paragraph
                // wrappers + body tspans without character overrides: the
                // Paragraph panel inserts an empty wrapper before flat text.
                if v.renderIsFlat {
                    return attributedWithSpacing(segStr, baseAttrs: attrs, kernPx: kernPx)
                }
                return styledLineAttributedString(
                    v,
                    shown: drawn.shown,
                    lineScalarRange: lineScalarStart..<lineScalarEnd,
                    effectiveFs: effectiveFs,
                    parentItalicFlag: parentItalicFlag,
                    kernPx: letterSpacingPx(v.letterSpacing, "", fontSize: effectiveFs),
                    kerningPx: letterSpacingPx("", v.kerning, fontSize: effectiveFs)
                )
            }()
            // Point-text anchor: the line starts `anchorShift(w)` left of
            // where the layout put it, `w` the width of exactly the runs this
            // line draws (a trailing hard break excluded, as the bounds split
            // on it). Always 0 for area text, and 0 under the default anchor,
            // so every other text draws as before. Mirrors Rust's canvas.
            let anchorDx: Double = {
                if v.textAnchor.isEmpty || v.isAreaText { return 0 }
                if apart, line.glyphStart < line.glyphEnd {
                    return v.anchorShift(lay.glyphs[line.glyphEnd - 1].right - lay.glyphs[line.glyphStart].x)
                }
                let drawn = lineStr.string.hasSuffix("\n")
                    ? lineStr.attributedSubstring(from: NSRange(location: 0, length: lineStr.length - 1))
                    : lineStr
                let w = CTLineGetTypographicBounds(CTLineCreateWithAttributedString(drawn), nil, nil, nil)
                return v.anchorShift(Double(w))
            }()
            let lineX = layoutLineX + anchorDx
            // A justified line is drawn word by word, as a line set whole has the
            // face's own space between them: a glue laid out wider or narrower than
            // its character. Mirrors Rust `text_runs::stretched`.
            let lineGlyphs = Array(lay.glyphs[line.glyphStart..<line.glyphEnd])
            let stretched = lineGlyphs.contains { g in
                g.idx < line.end && !g.isTrailingSpace
                    && g.idx < chars.count && chars[g.idx].isWhitespace
                    && g.idx < perCharW.count
                    && abs((g.right - g.x) - perCharW[g.idx]) > 1e-6
            }
            let styled = !v.renderIsFlat, planStretched = styled && stretched
            let lineDecos = textLines(of: v, lay, line, size: effectiveFs, turn: rotRad, shown: drawn.shown, begins: shapedBegins)
            for l in lineDecos where l.below > 0 {
                guard l.fill != nil || l.stroke != nil else { continue }
                ctx.saveGState()
                ctx.translateBy(x: v.x + anchorDx + l.x0, y: v.y + l.baseline)
                ctx.scaleBy(x: l.h, y: l.v)
                ctx.rotate(by: l.angle)
                drawTextDecoration(ctx, rect: CGRect(x: 0, y: l.below - l.thick / 2, width: (l.x1 - l.x0) / l.h, height: l.thick), fill: l.fill, stroke: l.stroke)
                ctx.restoreGState()
            }
            // A TSPAN's own rotation, or the element's on STYLED text (TSPAN.md
            // "Rotation"): each glyph turns about its own baseline origin and
            // the pen advances un-rotated. Such a line, a stretched styled
            // line, or a stroked styled line draws tspan by tspan in each one's
            // own fill and stroke: a stretched line word by word, each word at
            // its first glyph's layout x, else each portion at its first glyph's
            // x; a turned portion one glyph per frame at its own angle (a
            // tspan's rotate, else the element's), at the glyph's layout x, so a
            // turned line keeps its stretch. Mirrors Rust's shared plan
            // (`text_runs::plan`: `word_runs`, then `per_glyph`).
            let rotatedTspan = styled
                && (rotRad != 0.0 || v.tspans.contains { ($0.rotate ?? 0) != 0 })
            if apart || rotatedTspan || planStretched || hasTspanStroke || (styled && v.stroke != nil) {
                let glyphX = { (idx: Int) -> Double? in
                    lineGlyphs.first(where: { $0.idx == idx }).map { v.x + anchorDx + $0.x }
                }
                var scalarPos = 0
                var strPos = 0
                for (t, shownText) in zip(v.tspans, drawn.shown) {
                    let scalarsInT = Array(shownText.unicodeScalars)
                    let tStart = scalarPos
                    scalarPos += scalarsInT.count
                    let s = max(lineScalarStart, tStart), e = min(lineScalarEnd, scalarPos)
                    if s >= e { continue }
                    // This portion's scalar slice of `lineStr`, matching
                    // `styledLineAttributedString` exactly.
                    let own = String(String.UnicodeScalarView(scalarsInT[(s - tStart)..<(e - tStart)]))
                    let len = (own as NSString).length
                    // The portion's own shift moves its baseline (y down), in the
                    // place of the attribute.
                    let mPiece = NSMutableAttributedString(
                        attributedString: lineStr.attributedSubstring(from: NSRange(location: strPos, length: len)))
                    mPiece.removeAttribute(.baselineOffset, range: NSRange(location: 0, length: mPiece.length))
                    let piece: NSAttributedString = mPiece
                    let portionY = baselineY + pieceDown(t, text: v.fontSize, lineDown: lineDown)
                    let scale = pieceScale(v, t)
                    strPos += len
                    let angle = t.rotate.map { $0 * (Double.pi / 180) } ?? rotRad
                    let effFill = t.effectiveFill(v.fill)
                    let effStroke = t.effectiveStroke(v.stroke)
                    // The portion's characters: (range in `piece`, whole-text
                    // letter index in `drawContent`), and the pieces it draws as:
                    // its words on a stretched line, else the whole portion.
                    let ns = piece.string as NSString
                    var glyphs: [(r: NSRange, idx: Int)] = []
                    var at = 0
                    var pieceScalar = s
                    while at < ns.length {
                        let r = ns.rangeOfComposedCharacterSequence(at: at)
                        let sub = ns.substring(with: r)
                        let letterIdx = pieceScalar < letterOwners.count ? letterOwners[pieceScalar] : line.end
                        glyphs.append((r, letterIdx))
                        pieceScalar += sub.unicodeScalars.count
                        at = r.location + r.length
                    }
                    var pieces: [ArraySlice<(r: NSRange, idx: Int)>] = []
                    if planStretched {
                        var from: Int? = nil
                        for (i, g) in glyphs.enumerated() {
                            let ws = ns.substring(with: g.r).allSatisfy { $0.isWhitespace }
                            if ws, let f = from { pieces.append(glyphs[f..<i]); from = nil }
                            if !ws && from == nil { from = i }
                        }
                        if let f = from { pieces.append(glyphs[f...]) }
                    } else if !glyphs.isEmpty {
                        pieces = [glyphs[...]]
                    }
                    let faceMeasure: ((String) -> Double)? = angle != 0
                        ? RangeFace(t, of: v, sizeScale: sizeScale).measurer()
                        : nil
                    for p in pieces {
                        guard let first = p.first, let last = p.last else { continue }
                        if angle == 0 {
                            guard let x = glyphX(first.idx) else { continue }
                            let span = NSRange(location: first.r.location,
                                               length: last.r.location + last.r.length - first.r.location)
                            ctx.saveGState()
                            ctx.translateBy(x: x, y: portionY)
                            ctx.scaleBy(x: scale.h, y: scale.v)
                            drawTextLine(ctx, piece.attributedSubstring(from: span), at: .zero, fill: effFill, stroke: effStroke)
                            ctx.restoreGState()
                            continue
                        }
                        let pieceText = p.map { ns.substring(with: $0.r) }.joined()
                        var pos = 0
                        for (_, shaped) in shapedLetters(pieceText, faceMeasure!) {
                            guard pos < p.count else { break }
                            let endPos = min(pos + shaped.count, p.count)
                            let firstG = p[p.index(p.startIndex, offsetBy: pos)]
                            let lastG = p[p.index(p.startIndex, offsetBy: endPos - 1)]
                            pos = endPos
                            guard let x = glyphX(firstG.idx) else { continue }
                            let span = NSRange(location: firstG.r.location,
                                               length: lastG.r.location + lastG.r.length - firstG.r.location)
                            ctx.saveGState()
                            ctx.translateBy(x: x, y: portionY)
                            ctx.scaleBy(x: scale.h, y: scale.v)
                            ctx.rotate(by: angle)
                            drawTextLine(ctx, piece.attributedSubstring(from: span), at: .zero, fill: effFill, stroke: effStroke)
                            ctx.restoreGState()
                        }
                    }
                }
            } else if styled || (rotRad == 0.0 && !stretched) {
                let anyTspanFill = v.tspans.contains { if case .paint = $0.fill { return true }; return false }
                drawTextLine(ctx, lineStr, at: CGPoint(x: lineX, y: baselineY), fill: v.fill, stroke: v.stroke, hasTspanFill: anyTspanFill)
            } else if rotRad == 0.0 {
                // Justified line: render word-by-word so each word
                // lands at the x the composer computed (with stretched
                // glue between words).
                let charsV = Array(segStr)
                var wordBuf = ""
                var wordX: Double = 0
                var inWord = false
                for (i, g) in lineGlyphs.enumerated() {
                    let ch: Character? = i < charsV.count ? charsV[i] : nil
                    let isWs = ch.map { $0.isWhitespace } ?? true
                    if !isWs && !g.isTrailingSpace {
                        if !inWord {
                            wordX = v.x + anchorDx + g.x
                            inWord = true
                            wordBuf = ""
                        }
                        if let c = ch { wordBuf.append(c) }
                    } else if inWord {
                        let str = attributedWithSpacing(wordBuf, baseAttrs: attrs, kernPx: kernPx)
                        drawTextLine(ctx, str, at: CGPoint(x: wordX, y: baselineY), fill: v.fill, stroke: v.stroke)
                        inWord = false
                    }
                }
                if inWord {
                    let str = attributedWithSpacing(wordBuf, baseAttrs: attrs, kernPx: kernPx)
                    drawTextLine(ctx, str, at: CGPoint(x: wordX, y: baselineY), fill: v.fill, stroke: v.stroke)
                }
            } else {
                // Each shaped letter (including face-joined virama conjuncts) turns about its own place on the line.
                for (start, letter) in shapedLetters(segStr, measure) {
                    guard start < lineGlyphs.count else { break }
                    let g = lineGlyphs[start]
                    let chStr = attributedWithSpacing(letter, baseAttrs: attrs, kernPx: kernPx)
                    ctx.saveGState()
                    ctx.translateBy(x: v.x + anchorDx + g.x, y: baselineY)
                    ctx.rotate(by: rotRad)
                    drawTextLine(ctx, chStr, at: .zero, fill: v.fill, stroke: v.stroke)
                    ctx.restoreGState()
                }
            }
            for l in lineDecos where l.below < 0 {
                guard l.fill != nil || l.stroke != nil else { continue }
                ctx.saveGState()
                ctx.translateBy(x: v.x + anchorDx + l.x0, y: v.y + l.baseline)
                ctx.scaleBy(x: l.h, y: l.v)
                ctx.rotate(by: l.angle)
                drawTextDecoration(ctx, rect: CGRect(x: 0, y: l.below - l.thick / 2, width: (l.x1 - l.x0) / l.h, height: l.thick), fill: l.fill, stroke: l.stroke)
                ctx.restoreGState()
            }
            if line.trailingHyphen && (styled || rotRad == 0.0) {
                // Hyphenation broke a word at end of line. The
                // composer reserved space for the hyphen but the
                // source content has no hyphen char, so the
                // renderer must draw the glyph itself. The synthetic
                // hyphen sits at the line's rightmost glyph x —
                // derive it from the last glyph (which the composer
                // emitted with width = hyphen_w).
                let hyphenX = lineGlyphs
                    .filter { !$0.isTrailingSpace }
                    .last
                    .map { v.x + anchorDx + $0.x } ?? lineX
                // Styled text draws it in the broken word's tspan, at that
                // tspan's angle on a turned line, as the shared plan's
                // hyphen run (`text_runs::plan`).
                var hAttrs = attrs
                var hAngle = 0.0
                var hFill = v.fill
                var hStroke = v.stroke
                var hDown = 0.0, hScale = (h: 1.0, v: 1.0)
                if styled && lineStr.length > 0 {
                    hAttrs = lineStr.attributes(at: lineStr.length - 1, effectiveRange: nil)
                    if let i = rangeOfLineEnd(rangeEdges, line.end) {
                        let t = v.tspans[i]
                        hAngle = t.rotate.map { $0 * (Double.pi / 180) } ?? rotRad
                        hFill = t.effectiveFill(v.fill)
                        hStroke = t.effectiveStroke(v.stroke)
                        hDown = pieceDown(t, text: v.fontSize, lineDown: lineDown)
                        hScale = pieceScale(v, t)
                        hAttrs[.baselineOffset] = nil
                    }
                }
                let str = NSAttributedString(string: "-", attributes: hAttrs)
                ctx.saveGState()
                ctx.translateBy(x: hyphenX, y: baselineY + hDown)
                ctx.scaleBy(x: hScale.h, y: hScale.v)
                ctx.rotate(by: hAngle)
                drawTextLine(ctx, str, at: .zero, fill: hFill, stroke: hStroke)
                ctx.restoreGState()
            }
        }
        // Phase 6: list markers, one per paragraph start
        // (`listMarkerParagraphs`: each wrapper's first line and each
        // line after a hard break), counted by the §Counter run rule.
        if !pSegs.isEmpty {
            for sp in listMarkerParagraphs(lines: lay.lines, segs: pSegs) {
                guard let style = sp.style, !style.isEmpty else { continue }
                let marker = markerText(style, counter: sp.counter)
                if marker.isEmpty { continue }
                let line = lay.lines[sp.lineIdx]
                let baselineY = v.y + line.baselineY
                let markerX = v.x + sp.leftIndent
                let str = attributedWithSpacing(marker, baseAttrs: attrs, kernPx: kernPx)
                drawTextLine(ctx, str, at: CGPoint(x: markerX, y: baselineY), fill: v.fill, stroke: v.stroke)
            }
        }
        ctx.restoreGState()

    case .textPath(let v):
        // Type on a path as every app draws it (TYPE_TOOL.md): each range in its own
        // face, in its case, spaced and underlined as the Character panel says, every
        // letter turned to the path. What would move a letter off the path (a baseline
        // shift, a scale, a turn of its own) is not drawn. Mirrors Rust `along_path`.
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        let walk = PathWalk(v.d), total = walk.total, color = letterColor(v.fill)
        guard total > 0 else { break }
        ctx.saveGState()
        ctx.textMatrix = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: 0)
        let ranges = v.tspans.map { applyTextTransform($0.textTransform ?? v.textTransform, $0.fontVariant ?? v.fontVariant, $0.content) }
        let wholePath = ranges.joined()
        let pathOwners = wholeLetterOwners(wholePath)
        let pathEdges = wholeRangeEdges(ranges)
        let faces = v.tspans.map { RangeFace($0, family: v.fontFamily, size: v.fontSize, weight: v.fontWeight, style: v.fontStyle) }
        let measurers = faces.map { $0.measurer() }
        // Build one attributed string + unspaced width + spacing per WHOLE-TEXT
        // letter (row 719), preserving each scalar's own tspan face/color while
        // keeping a cross-tspan cluster (e.g. `e` + bold `\u{0301}`) together on
        // the curve and spaced once, and joining virama-shaped conjuncts within
        // each range's face (row 710).
        var letterPieces = (0..<wholePath.count).map { _ in NSMutableAttributedString() }
        var letterW = Array(repeating: 0.0, count: wholePath.count)
        // Whole-text letter spacing less interior ends of face-joined virama
        // conjuncts (row 719 + row 710): one shared helper `shapedSpacingAfterRuns`.
        let letterSp = shapedSpacingAfterRuns(ranges, measurers, spacings: pathSpacings(v))
        var letterTspan = Array(repeating: 0, count: wholePath.count)
        var letterJoinNext = Array(repeating: false, count: wholePath.count)
        for i in v.tspans.indices {
            for li in pathEdges[i]..<pathEdges[i + 1] where li < letterTspan.count {
                letterTspan[li] = i
            }
        }
        var pathScalar = 0
        for (t, (shown, (face, faceMeasure))) in zip(v.tspans, zip(ranges, zip(faces, measurers))) {
            let tAttrs = face.drawn.attributes(letterColor(t.effectiveFill(v.fill)))
            let ws = letterWidths(shown, faceMeasure)
            for (start, piece) in shapedLetters(shown, faceMeasure) {
                let pChars = Array(piece)
                for (k, ch) in pChars.enumerated() {
                    let idx = start + k
                    let width = idx < ws.count ? ws[idx] : 0.0
                    if pathScalar < pathOwners.count {
                        let li = pathOwners[pathScalar]
                        letterPieces[li].append(NSAttributedString(string: String(ch), attributes: tAttrs))
                        letterW[li] += width
                        if k + 1 < pChars.count {
                            letterJoinNext[li] = true
                        }
                    }
                    pathScalar += ch.unicodeScalars.count
                }
            }
        }
        let totalAdvance = zip(letterW, letterSp).reduce(0.0) { $0 + $1.0 + $1.1 }
        var at = v.startArc(total: total, advance: totalAdvance)
        let anyPathTspanFill = v.tspans.contains { if case .paint = $0.fill { return true }; return false }
        var li = 0
        letters: while li < wholePath.count {
            let firstLi = li
            let combined = NSMutableAttributedString(attributedString: letterPieces[li])
            var width = letterW[li], sp = letterSp[li]
            while letterJoinNext[li] && li + 1 < wholePath.count {
                li += 1
                combined.append(letterPieces[li])
                width += letterW[li]
                sp += letterSp[li]
            }
            li += 1
            let t = v.tspans[letterTspan[firstLi]]
            let face = faces[letterTspan[firstLi]]
            let lines = linesWorn(v.textDecoration, t, face.size)
            let effFill = t.effectiveFill(v.fill)
            let effStroke = t.effectiveStroke(v.stroke)
            let decoFill = t.textDecoration != nil ? effFill : v.fill
            let decoStroke = t.textDecoration != nil ? effStroke : v.stroke
            let middle = at + width / 2
            guard middle <= total else { break letters }
            if middle >= 0 {
                let (x, y, angle) = walk.at(middle)
                ctx.saveGState()
                ctx.translateBy(x: x, y: y)
                ctx.rotate(by: angle)
                for l in lines where l.below > 0 {
                    drawTextDecoration(ctx, rect: CGRect(x: -width / 2, y: l.below - l.thick / 2, width: width + sp, height: l.thick), fill: decoFill, stroke: decoStroke)
                }
                drawTextLine(ctx, combined, at: CGPoint(x: -width / 2, y: 0), fill: effFill, stroke: effStroke, hasTspanFill: anyPathTspanFill)
                for l in lines where l.below < 0 {
                    drawTextDecoration(ctx, rect: CGRect(x: -width / 2, y: l.below - l.thick / 2, width: width + sp, height: l.thick), fill: decoFill, stroke: decoStroke)
                }
                ctx.restoreGState()
            }
            at += width + sp
        }
        ctx.restoreGState()

    case .group(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        // Thread the accumulated ALPHA: a child must multiply into the
        // ancestors' product, not replace it.
        for child in v.children {
            drawElement(ctx, child, ancestorVis: effective, ancestorAlpha: baseAlpha)
        }

    case .layer(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        for child in v.children {
            drawElement(ctx, child, ancestorVis: effective, ancestorAlpha: baseAlpha)
        }

    // ⭐ THE LIVE TRANSFORM OPERATION (council 2026-10-16, ruling 4). Like a
    // group: the child draws itself, under the wrapper's own transform and
    // alpha. See `drawTransformed`.
    case .live(.transformed(let t)):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, t.transform)
        drawTransformed(ctx, t, ancestorVis: effective, ancestorAlpha: baseAlpha)

    // A live copy draws what its original draws (SYMBOLS.md §3), under the
    // copy's own transform and opacity.
    case .live(.reference(let r)):
        guard let original = r.drawn(_currentRefResolver) else { break }
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, r.transform)
        let outside = _currentRefResolver
        _currentRefResolver = Within(outside: outside, original: r.target)
        defer { _currentRefResolver = outside }
        drawElement(ctx, original, ancestorVis: effective, ancestorAlpha: baseAlpha)

    case .live(let v):
        // Evaluate the live element, resolving references against the
        // render-scoped resolver. The cycle guard is a fresh local per
        // top-level evaluate. Mirrors the Rust render arm.
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        var visiting = VisitSet()
        // Its curves are drawn as curves, and it is read even-odd (LIVE.md,
        // *From an element to its outline*). A transformed one and a live copy
        // are drawn by the arms above.
        let shape = ShapeOutline(v.outlineWith(_currentRefResolver, &visiting).toPath(), rule: FillRule(boolResultFillRule))
        if outline {
            drawOutline(ctx, shape.exact)
        } else {
            drawShape(ctx, shape, fill: v.fill, stroke: v.stroke)
        }
    }
    ctx.restoreGState()
}

// MARK: - The live transform operation (council 2026-10-16, ruling 4)

/// Draw a `TransformedElem`. Scale Strokes ON draws the child UNDER the
/// matrix, so CoreGraphics strokes in the transformed space (outlined, then
/// scaled, for any matrix). OFF draws a copy of the child whose coordinates
/// are MAPPED through the matrix (`drawnKept`, by the function Release
/// Transform uses), so the stroke keeps its authored width on every edge. The same two drawings as jas_dioxus
/// `emit_transformed`, which maps at the painter instead of the element.
func drawTransformed(_ ctx: CGContext, _ t: TransformedElem, ancestorVis: Visibility, ancestorAlpha: Double) {
    if t.scaleStrokes {
        ctx.saveGState()
        applyTransform(ctx, t.matrix)
        drawElement(ctx, t.child, ancestorVis: ancestorVis, ancestorAlpha: ancestorAlpha)
        ctx.restoreGState()
    } else if let (child, within) = drawnKept(t, _currentRefResolver) {
        let outside = _currentRefResolver
        _currentRefResolver = within
        defer { _currentRefResolver = outside }
        drawElement(ctx, child, ancestorVis: ancestorVis, ancestorAlpha: ancestorAlpha)
    }
}

// MARK: - Selection overlay drawing

private let selectionColor = CGColor(srgbRed: 0, green: 0.47, blue: 1.0, alpha: 1.0)
private let handleSize: CGFloat = handleDrawSize

/// Whether to draw the blue bounding-box outline + corner-square
/// handles around each selected element. Control-point handles for
/// path/textPath anchors are still drawn regardless. Defaults to
/// `false` so the selection bbox doesn't clutter the canvas; flip to
/// `true` to get the old behavior back.
public let showSelectionBBox: Bool = false

/// Combined transform SCALE of the element at `path` — the geometric mean of
/// the linear part, `sqrt(|det|)`, multiplied over the element's own transform
/// and every ancestor (group/layer) transform.
///
/// The selection OUTLINE trace and the bezier tangent handles are drawn UNDER
/// the element transform; dividing their fixed pen widths / circle radii by this
/// factor cancels the element transform's scaling; the overlay divides by
/// `selectionOutlineScaleAtZoom`, which also cancels the zoom. Returns 1.0 when
/// there is no transform.
///
/// Mirrors the Python reference `selection_outline_scale` (ref commit
/// 107505da): `det` is multiplicative, so order does not matter — just multiply
/// `sqrt(|det|)` of each non-nil transform on the path.
func selectionOutlineScale(_ doc: Document, _ path: ElementPath) -> Double {
    guard !path.isEmpty else { return 1.0 }
    func isContainer(_ e: Element) -> Bool {
        switch e {
        case .group, .layer, .live(.transformed): return true
        default: return false
        }
    }
    var node: Element = .layer(doc.layers[path[0]])
    var transforms: [Transform?] = []
    if path.count > 1 {
        transforms.append(doc.layers[path[0]].transform)
        for idx in path[1..<path.count - 1] {
            guard isContainer(node) else { return 1.0 }
            let children = elemChildren(node)
            guard idx < children.count else { return 1.0 }
            node = children[idx]
            transforms.append(node.childFrameTransform)
        }
        guard isContainer(node) else { return 1.0 }
        let children = elemChildren(node)
        guard let lastIdx = path.last, lastIdx < children.count else { return 1.0 }
        node = children[lastIdx]
    }
    transforms.append(node.transform)
    var scale = 1.0
    for t in transforms {
        if let t = t {
            let det = abs(t.a * t.d - t.b * t.c)
            if det > 0.0 {
                scale *= det.squareRoot()
            }
        }
    }
    return scale
}

/// The single bounding box that outlines a SELECTED CONTAINER, or nil if this
/// element is not a container (it strokes its own geometry instead) or has no
/// extent to outline.
///
/// Split out from `drawElementOverlay` so the decision is assertable without a
/// `CGContext`: the drawing is one `addRect`, and what was actually wrong was
/// the decision, not the drawing. Twin of the `is_container` branch in Rust's
/// `canvas/render.rs`, zero-extent guard included.
func containerSelectionOutlineRect(_ elem: Element) -> CGRect? {
    switch elem {
    case .group, .layer:
        let b = elem.bounds
        guard b.width > 0, b.height > 0 else { return nil }
        return CGRect(x: b.x, y: b.y, width: b.width, height: b.height)
    default:
        return nil
    }
}

/// ``containerSelectionOutlineRect`` for a container whose members may measure
/// something ELSEWHERE in the document.
///
/// A container's box is the UNION of its children, so a symbol-instance child
/// does not merely go unmeasured — its zero box is a phantom point AT THE
/// ORIGIN that the union swallows, and the group's outline stretches back
/// across empty canvas to (0,0). Twin of the resolved arm in Rust's
/// `draw_selection_overlays`.
func containerSelectionOutlineRect(_ elem: Element,
                                   resolvedBy resolver: ElementResolver) -> CGRect? {
    switch elem {
    // A live copy is one thing, whatever its original is made of: a box too.
    case .group, .layer, .live(.reference):
        guard let b = resolvedBoundsWith(elem, resolver, { $0.bounds }),
              b.width > 0, b.height > 0 else { return nil }
        return CGRect(x: b.x, y: b.y, width: b.width, height: b.height)
    default:
        return nil
    }
}

/// Draw an element's selection overlay (outline + control handles).
/// Internal so tools can call it via the ToolContext. `kind` decides
/// which control points are highlighted (and gets handle decoration);
/// Draw the selection overlay for one element.
///
/// Rule: every selected element (except Text/TextPath) is outlined
/// by re-tracing its own geometry in bright blue, and its control-
/// point squares are drawn on top. A CP listed in `kind` is filled
/// blue; the rest are filled white. On `.all` every CP is filled
/// blue — the whole element is grabbable.
///
/// Text and TextPath are the exception: they get a plain bounding-
/// box rectangle (for area text the bbox aligns with the explicit
/// area dimensions; for point text it wraps the glyphs). No CP
/// squares for Text/TextPath.
///
/// Groups and Layers emit no overlay themselves — their descendants
/// are individually in the selection (see `selectElement`) and draw
/// their own highlights.
func drawElementOverlay(_ ctx: CGContext, _ elem: Element, kind: SelectionKind = .partial(SortedCps()),
                        outlineScale: Double = 1.0,
                        resolvedBy resolver: ElementResolver) {
    // Counter-scale fixed pen widths / circle radii by `outlineScale`, the
    // element transform's scale times the view zoom
    // (`selectionOutlineScaleAtZoom`), so the overlay, drawn UNDER both, is a
    // fixed screen size at every element scale and zoom, like the squares.
    let inv: CGFloat = outlineScale > 1e-6 ? CGFloat(1.0 / outlineScale) : 1.0
    ctx.setStrokeColor(selectionColor)
    ctx.setLineWidth(inv)
    ctx.setLineDash(phase: 0, lengths: [])

    // Text: bounding-box highlight + corner CP squares so the user
    // can grab a corner to drag/resize. Falls through to the bottom of
    // the function so the standard handle squares render at the four
    // bound corners (controlPointPositions returns them for text).
    if case .text = elem {
        let b = elem.bounds
        ctx.addRect(CGRect(x: b.x, y: b.y, width: b.width, height: b.height))
        ctx.strokePath()
    } else if case .textPath = elem {
        // TextPath: bounding-box highlight only. The path's own anchor
        // points are edited via the Anchor Point tool, not the
        // Selection tool, so no corner handles here.
        let b = elem.bounds
        ctx.addRect(CGRect(x: b.x, y: b.y, width: b.width, height: b.height))
        ctx.strokePath()
        return
    }

    // Groups and Layers: ONE bbox around the contents.
    //
    // This used to `return` and draw nothing, on the premise that "descendants
    // are individually in the selection and draw their own highlights". That
    // premise is Rust's container expansion in `doc.set_selection`
    // (`interpreter/effects.rs`), which JasSwift does not do — so the
    // descendants were never in the selection and a selected group showed NO
    // highlight at all. Found by JYH at council 2026-07-29, clicking the group
    // the GROUPMOVE fix had just made draggable.
    //
    // Third consumer found resting on that same premise, after
    // `moveControlPoints` (a group would not move) and `copySelection` (a copy
    // damaged its source). §20 rules the expansion away, so Rust would have
    // joined them.
    //
    // Rust already renders this and states the rule (`canvas/render.rs`): "per
    // the vector-illustration convention, a selected Group is shown as a single
    // bbox around its contents — not as individual descendant outlines". The
    // zero-extent guard is mirrored from there: stroking an empty container's
    // bounds would draw a dot at its origin. Handle squares stay absent —
    // `selectionHandleRects` already returns [] for containers in both ports.
    if let outline = containerSelectionOutlineRect(elem, resolvedBy: resolver) {
        ctx.addRect(outline)
        ctx.strokePath()
        return
    }
    if case .group = elem { return }
    if case .layer = elem { return }

    // All other shapes: stroke the element's own geometry in blue.
    switch elem {
    case .line(let v):
        ctx.move(to: CGPoint(x: v.x1, y: v.y1))
        ctx.addLine(to: CGPoint(x: v.x2, y: v.y2))
        ctx.strokePath()
    case .rect(let v):
        if v.rx > 0 || v.ry > 0 {
            let path = CGPath(roundedRect: CGRect(x: v.x, y: v.y, width: v.width, height: v.height),
                              cornerWidth: v.rx, cornerHeight: v.ry, transform: nil)
            ctx.addPath(path)
        } else {
            ctx.addRect(CGRect(x: v.x, y: v.y, width: v.width, height: v.height))
        }
        ctx.strokePath()
    case .ellipse(let v):
        ctx.addEllipse(in: CGRect(x: v.cx - v.rx, y: v.cy - v.ry, width: v.rx * 2, height: v.ry * 2))
        ctx.strokePath()
    case .polyline(let v):
        if !v.points.isEmpty {
            ctx.move(to: CGPoint(x: v.points[0].0, y: v.points[0].1))
            for i in 1..<v.points.count { ctx.addLine(to: CGPoint(x: v.points[i].0, y: v.points[i].1)) }
            ctx.strokePath()
        }
    case .polygon(let v):
        if !v.points.isEmpty {
            ctx.move(to: CGPoint(x: v.points[0].0, y: v.points[0].1))
            for i in 1..<v.points.count { ctx.addLine(to: CGPoint(x: v.points[i].0, y: v.points[i].1)) }
            ctx.closePath()
            ctx.strokePath()
        }
    case .path(let v):
        buildPath(ctx, v.d)
        ctx.strokePath()
    case .live(let v):
        // Trace the evaluated geometry (resolving references against the
        // render-scoped resolver) so a selected reference / compound is
        // outlined. Mirrors the Rust selection-geometry trace arm.
        var visiting = VisitSet()
        buildPath(ctx, v.outlineWith(_currentRefResolver, &visiting).toPath())
        ctx.strokePath()
    default:
        break
    }

    // Draw Bezier handles for selected path control points. The pen width +
    // circle radius are counter-scaled by `inv` so the element transform never
    // thickens them (mirrors the outline pen above).
    let handleCircleRadius: CGFloat = 3.0 * inv
    let pathD: [PathCommand]?
    switch elem {
    case .path(let v): pathD = v.d
    default: pathD = nil
    }
    let cpHighlight = kind.toSorted(total: elem.controlPointCount).toArray()
    if let d = pathD, !cpHighlight.isEmpty {
        let anchors = elem.controlPointPositions
        for cpIdx in cpHighlight {
            guard cpIdx < anchors.count else { continue }
            let (ax, ay) = anchors[cpIdx]
            let (hIn, hOut) = pathHandlePositions(d, anchorIdx: cpIdx)
            ctx.setStrokeColor(selectionColor)
            ctx.setLineWidth(inv)
            if let (hx, hy) = hIn {
                ctx.move(to: CGPoint(x: ax, y: ay))
                ctx.addLine(to: CGPoint(x: hx, y: hy))
                ctx.strokePath()
                ctx.addEllipse(in: CGRect(x: hx - handleCircleRadius, y: hy - handleCircleRadius,
                                          width: handleCircleRadius * 2, height: handleCircleRadius * 2))
                ctx.setFillColor(.white)
                ctx.fillPath()
                ctx.addEllipse(in: CGRect(x: hx - handleCircleRadius, y: hy - handleCircleRadius,
                                          width: handleCircleRadius * 2, height: handleCircleRadius * 2))
                ctx.setStrokeColor(selectionColor)
                ctx.strokePath()
            }
            if let (hx, hy) = hOut {
                ctx.move(to: CGPoint(x: ax, y: ay))
                ctx.addLine(to: CGPoint(x: hx, y: hy))
                ctx.strokePath()
                ctx.addEllipse(in: CGRect(x: hx - handleCircleRadius, y: hy - handleCircleRadius,
                                          width: handleCircleRadius * 2, height: handleCircleRadius * 2))
                ctx.setFillColor(.white)
                ctx.fillPath()
                ctx.addEllipse(in: CGRect(x: hx - handleCircleRadius, y: hy - handleCircleRadius,
                                          width: handleCircleRadius * 2, height: handleCircleRadius * 2))
                ctx.setStrokeColor(selectionColor)
                ctx.strokePath()
            }
        }
    }

    // NOTE: the control-point handle SQUARES are intentionally NOT drawn here.
    // They are drawn by `drawSelectionOverlays` via `selectionHandleRects` at a
    // FIXED screen size under the view transform only, so an element's transform
    // moves them but never scales the glyphs. The outline + bezier handles above
    // stay under the element transform (they trace the geometry).
}

/// Path children, including a Transformed wrapper's single child (route 4
/// slice 3b); see `Element.pathChildren`.
private func elemChildren(_ e: Element) -> [Element] { e.pathChildren }

// MARK: - Artboard rendering (ARTBOARDS.md §Canvas appearance)
//
// Z-order passes, back to front:
//   2. draw_artboard_fills       (per artboard, list order)
//   4. draw_fade_overlay         (dims off-artboard regions)
//   5. draw_artboard_borders     (thin default borders)
//   6. draw_artboard_accent      (panel-selected accent — 2px outer)
//   7. draw_artboard_labels      ("N  Name" above top-left)
//   8. draw_artboard_display_marks (center mark / cross hairs / safe areas)
//
// Phase-D first pass: colours are hardcoded constants; proper theme
// integration waits on threading the theme through CanvasNSView.

private let artboardBorderColor = CGColor(gray: 0.2, alpha: 1.0)
/// Pasteboard (canvas background outside artboards). Medium gray so
/// white artboards stand out as "paper on a layout table." Hardcoded
/// pending the Phase-D theme threading; follows the vector-illustration
/// pasteboard convention rather than the dock theme.
private let canvasBackgroundColor = CGColor(gray: 0.47, alpha: 1.0)
/// Default fill drawn for an artboard whose `fill` is `.transparent`.
/// Without this the canvas-bg color would show through and there'd be
/// no visual distinction between artboard and pasteboard.
private let artboardDefaultFillColor = CGColor(gray: 1.0, alpha: 1.0)
private let artboardAccentColor = CGColor(srgbRed: 0, green: 120.0/255.0, blue: 215.0/255.0, alpha: 0.95)
private let artboardMarkColor = CGColor(gray: 0.6, alpha: 1.0)
private let artboardLabelColor = CGColor(gray: 0.8, alpha: 1.0)
private let artboardFadeColor = CGColor(gray: 160.0/255.0, alpha: 0.5)

private func cgColorFromHex(_ hex: String) -> CGColor? {
    guard hex.hasPrefix("#"), hex.count == 7 else { return nil }
    let r = hex.dropFirst(1).prefix(2)
    let g = hex.dropFirst(3).prefix(2)
    let b = hex.dropFirst(5).prefix(2)
    guard let rv = UInt8(r, radix: 16),
          let gv = UInt8(g, radix: 16),
          let bv = UInt8(b, radix: 16) else { return nil }
    return CGColor(
        srgbRed: CGFloat(rv) / 255.0,
        green: CGFloat(gv) / 255.0,
        blue: CGFloat(bv) / 255.0,
        alpha: 1.0
    )
}

/// AMENDMENT A7.1 (row 209, ratified 11-22) on the Mac: the top-level
/// `layers` are the children of one knockout group whose initial backdrop
/// `B0` is what `backdrop` paints (nil: transparent, the isolated page). Per
/// child, premultiplied, `S ← (1 − f)·S + [T − (1 − f)·B0]` (coverage counts
/// once) with `T = B0` + the child's body and `f` its SHAPE, by Route D:
///
/// 1. erase — a `.destinationOut` transparency layer of the shape artwork:
///    `S ← S·(1 − f)`;
/// 2. add — a `.plusLighter` transparency layer holding the bracket: `B0`,
///    then the body NON-isolated against it (`T`), then a `.difference`
///    transparency layer holding `Q'` = `B0` erased by the shape, over an
///    opaque black kept inside `B0` (colour `(1 − f)·B0`, alpha `α_B0`). For
///    opaque operands `|T − Q'| = T − Q'`, since `T ≥ (1 − f)·B0`. It lands
///    as `S + [T − (1 − f)·B0]`. The bracket is already zero outside the
///    shape, so A7's `.destinationIn` keep is gone. With `backdrop == nil`
///    `Q'` is empty and is not drawn. ⛔ `.normal` in place of `.plusLighter`
///    is source-over, a contract violation.
///
/// Both platform behaviours this rests on (`.difference` of two opaque
/// pixels, plain and through a transparency layer, and `.plusLighter`
/// saturating alpha at 1 with the colour sum intact) are measured exact
/// within 1 by `A71MeasureTests`. ⚠️ Exact only where `B0` is opaque or empty
/// per pixel (addendum A7.1 §2); a partially transparent `B0` is the declared
/// limit, not priced. The shape artwork is the child drawn a second time with
/// `_knockoutShapeOpaque` set (THE SHAPE IS THE CALLER'S).
/// Row 216, A7.1's declared limit as a GUARD: Route D is exact only where B0
/// is opaque or empty per pixel (addendum A7.1 §2) and errs by up to 124/255
/// in between (row 213). Renders `backdrop` into a probe bitmap covering
/// `ctx`'s device clip, under `ctx`'s transform, and returns a refusal naming
/// the limit when any pixel is partially transparent; nil for an opaque
/// backdrop or none (the isolated page). `drawKnockoutLayers` hands a refusal
/// to `assertionFailure`, so it costs nothing in a release build.
internal func knockoutBackdropRefusal(_ ctx: CGContext, _ backdrop: ((CGContext) -> Void)?) -> String? {
    guard let backdrop else { return nil }
    let device = ctx.boundingBoxOfClipPath.applying(ctx.ctm).integral
    let w = Int(device.width), h = Int(device.height)
    guard w > 0, h > 0, w * h <= 64_000_000,
          let probe = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                                space: CGColorSpaceCreateDeviceRGB(),
                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
    probe.translateBy(x: -device.minX, y: -device.minY)
    probe.concatenate(ctx.ctm)
    backdrop(probe)
    guard let data = probe.data else { return nil }
    let px = data.assumingMemoryBound(to: UInt8.self)
    for i in stride(from: 3, to: w * h * 4, by: 4) where px[i] != 0 && px[i] != 255 {
        return "A7.1 §2: a knockout group opened over a partially transparent backdrop (pixel \(i / 4) of \(w)x\(h), alpha \(px[i])); Route D is exact only where B0 is opaque or empty. Paint B0 opaque or empty first, or bring the limit to a ruling."
    }
    return nil
}

internal func drawKnockoutLayers(_ ctx: CGContext, _ layers: [Layer],
                                 backdrop: ((CGContext) -> Void)?) {
    func shape(_ layer: Layer) {
        beginLayer(ctx)
        ctx.setBlendMode(.normal)
        ctx.setAlpha(1.0)
        withKnockoutShapeOpaque { drawElement(ctx, .layer(layer)) }
        ctx.endTransparencyLayer()
    }
    #if DEBUG
    if let refusal = knockoutBackdropRefusal(ctx, backdrop) { assertionFailure(refusal) }
    #endif
    for layer in layers {
        // 1. S ← S·(1 − f)
        ctx.saveGState()
        ctx.setBlendMode(.destinationOut)
        shape(layer)
        ctx.restoreGState()
        // 2. S ← S + [T − (1 − f)·B0]
        ctx.saveGState()
        ctx.setBlendMode(.plusLighter)
        beginLayer(ctx)
        ctx.setBlendMode(.normal)
        ctx.setAlpha(1.0)
        backdrop?(ctx)
        drawElement(ctx, .layer(layer))
        if let backdrop {
            // T ← |T − Q'|, Q' = (1 − f)·B0 over black inside B0.
            layered(.difference) {
                layered(.normal) {
                    ctx.setFillColor(CGColor(gray: 0, alpha: 1))
                    ctx.fill(ctx.boundingBoxOfClipPath)
                    layered(.destinationIn) { backdrop(ctx) }
                }
                layered(.normal) {
                    backdrop(ctx)
                    ctx.saveGState()
                    ctx.setBlendMode(.destinationOut)
                    shape(layer)
                    ctx.restoreGState()
                }
            }
        }
        ctx.endTransparencyLayer()
        ctx.restoreGState()
    }

    /// `body` drawn into a transparency layer that composites back under `mode`.
    func layered(_ mode: CGBlendMode, _ body: () -> Void) {
        ctx.saveGState()
        ctx.setBlendMode(mode)
        beginLayer(ctx)
        ctx.setBlendMode(.normal)
        ctx.setAlpha(1.0)
        body()
        ctx.endTransparencyLayer()
        ctx.restoreGState()
    }
}

private func drawArtboardFills(_ ctx: CGContext, _ doc: Document) {
    for ab in doc.artboards {
        switch ab.fill {
        case .transparent:
            // Default to a white "paper" fill so the artboard reads as
            // distinct from the gray pasteboard. (A future "show
            // transparency grid" pref could opt out of this and draw
            // the checkerboard instead.)
            ctx.setFillColor(artboardDefaultFillColor)
            ctx.fill(CGRect(x: ab.x, y: ab.y, width: ab.width, height: ab.height))
        case .color(let hex):
            guard let cg = cgColorFromHex(hex) else { continue }
            ctx.setFillColor(cg)
            ctx.fill(CGRect(x: ab.x, y: ab.y, width: ab.width, height: ab.height))
        }
    }
}

private func drawFadeOverlay(_ ctx: CGContext, _ doc: Document, bounds: CGRect) {
    guard doc.artboardOptions.fadeRegionOutsideArtboard else { return }
    guard !doc.artboards.isEmpty else { return }
    // No-op now that the gray pasteboard + white artboard fills give
    // enough visual contrast on their own. The legacy implementation
    // here used `destinationOut` to punch artboards out of a darken
    // overlay, which wiped the artboard fill back to the context's
    // (black) backing — the original "all white canvas → black
    // artboard" smoke regression. Kept the function so the toggle
    // wiring still resolves; reinstate a non-destructive overlay
    // (additive darken outside artboards, computed via an inverse
    // rect path) if a future visual pass calls for it.
}

private func drawArtboardBorders(_ ctx: CGContext, _ doc: Document) {
    ctx.setStrokeColor(artboardBorderColor)
    ctx.setLineWidth(1.0)
    for ab in doc.artboards {
        ctx.stroke(CGRect(x: ab.x, y: ab.y, width: ab.width, height: ab.height))
    }
}

/// Z-layer 5b (PRINT.md §1A): red dashed bleed guide drawn just
/// outside each artboard when any documentSetup.bleed* is non-zero.
private func drawBleedGuides(_ ctx: CGContext, _ doc: Document) {
    let s = doc.documentSetup
    if s.bleedTop == 0 && s.bleedRight == 0 && s.bleedBottom == 0 && s.bleedLeft == 0 {
        return
    }
    ctx.saveGState()
    ctx.setStrokeColor(CGColor(srgbRed: 0.9, green: 0, blue: 0, alpha: 1))
    ctx.setLineWidth(1.0)
    ctx.setLineDash(phase: 0, lengths: [4, 4])
    for ab in doc.artboards {
        guard let r = s.bleedRect(forArtboard: ab) else { continue }
        ctx.stroke(CGRect(x: r.0, y: r.1, width: r.2, height: r.3))
    }
    ctx.restoreGState()
}

private func drawArtboardAccent(
    _ ctx: CGContext, _ doc: Document, selectedIds: [String]
) {
    guard !selectedIds.isEmpty else { return }
    let sel = Set(selectedIds)
    ctx.setStrokeColor(artboardAccentColor)
    ctx.setLineWidth(2.0)
    for ab in doc.artboards {
        guard sel.contains(ab.id) else { continue }
        let pad: CGFloat = 1.5
        ctx.stroke(CGRect(
            x: ab.x - pad, y: ab.y - pad,
            width: ab.width + 2 * pad, height: ab.height + 2 * pad
        ))
    }
}

private func drawArtboardLabels(_ ctx: CGContext, _ doc: Document) {
    for (i, ab) in doc.artboards.enumerated() {
        let label = "\(i + 1)  \(ab.name)" as NSString
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 11),
            .foregroundColor: NSColor(cgColor: artboardLabelColor) ?? .lightGray,
            .paragraphStyle: ltrParagraphStyle,
        ]
        let size = label.size(withAttributes: attrs)
        // Sit label just above the top-left corner.
        let rect = CGRect(
            x: ab.x,
            y: ab.y - size.height - 2,
            width: size.width,
            height: size.height
        )
        label.draw(in: rect, withAttributes: attrs)
    }
}

private func drawArtboardDisplayMarks(_ ctx: CGContext, _ doc: Document) {
    ctx.setStrokeColor(artboardMarkColor)
    ctx.setLineWidth(1.0)
    for ab in doc.artboards {
        let cx = ab.x + ab.width / 2
        let cy = ab.y + ab.height / 2
        if ab.showCenterMark {
            let arm: CGFloat = 5
            ctx.move(to: CGPoint(x: cx - arm, y: cy))
            ctx.addLine(to: CGPoint(x: cx + arm, y: cy))
            ctx.move(to: CGPoint(x: cx, y: cy - arm))
            ctx.addLine(to: CGPoint(x: cx, y: cy + arm))
            ctx.strokePath()
        }
        if ab.showCrossHairs {
            ctx.move(to: CGPoint(x: ab.x, y: cy))
            ctx.addLine(to: CGPoint(x: ab.x + ab.width, y: cy))
            ctx.move(to: CGPoint(x: cx, y: ab.y))
            ctx.addLine(to: CGPoint(x: cx, y: ab.y + ab.height))
            ctx.strokePath()
        }
        if ab.showVideoSafeAreas {
            for frac in [0.9, 0.8] as [CGFloat] {
                let w = ab.width * frac
                let h = ab.height * frac
                ctx.stroke(CGRect(
                    x: ab.x + (ab.width - w) / 2,
                    y: ab.y + (ab.height - h) / 2,
                    width: w, height: h
                ))
            }
        }
    }
}

/// Document-space control-point handle rects for the element at `path`.
///
/// Each rect is centered at the element-transformed control point and is a
/// constant `handleDrawSize` square, so an element's transform MOVES the
/// handles but never SCALES the handle glyphs (they stay a fixed grab size).
/// Returns `[]` for containers (Group/Layer) and Text/TextPath, which carry
/// no control-point squares (mirrors `drawElementOverlay`). The caller draws
/// these under the VIEW (pan/zoom) transform only, NOT the element transform.
///
/// Mirrors the Python reference `selection_handle_rects` (ref commit
/// 08b3f3a9): transforms are applied innermost-first — the element's own
/// transform, then each ancestor outward (layer last) — matching the
/// painter's combined CTM.
/// The selection outline's counter-scale AT A VIEW ZOOM: the element chain's
/// `selectionOutlineScale` times the zoom (a non-view zoom, `<= 0` or NaN,
/// counts as 1, as the squares' `handleZoom` does). A 1 px pen or a 3 px
/// tangent-handle radius divided by this is a fixed SCREEN size at every zoom.
/// Finding 9's scope, ruled 2026-10-31: the outline is chrome, like the squares.
/// Mirrors Rust `selection_outline_scale_at_zoom`.
func selectionOutlineScaleAtZoom(_ doc: Document, _ path: ElementPath, zoom: CGFloat) -> Double {
    let z: CGFloat = zoom > 0 && zoom.isFinite ? zoom : 1
    return selectionOutlineScale(doc, path) * Double(z)
}

///
/// `resolver` is the caller's when it draws a whole selection: an index for
/// each element of it took the square of the drawing's size (row 566).
func selectionHandleRects(_ doc: Document, _ path: ElementPath, zoom: CGFloat = 1, resolver: ElementResolver? = nil) -> [CGRect] {
    guard !path.isEmpty else { return [] }
    // Resolve the element + collect ancestor transforms (outermost first).
    var node: Element = .layer(doc.layers[path[0]])
    var ancestors: [Transform?] = []
    // A Layer is a Group subclass in the reference, so both `.group` and
    // `.layer` are valid containers to descend through.
    func isContainer(_ e: Element) -> Bool {
        switch e {
        case .group, .layer, .live(.transformed): return true
        default: return false
        }
    }
    if path.count > 1 {
        ancestors.append(doc.layers[path[0]].transform)  // layer
        for idx in path[1..<path.count - 1] {
            guard isContainer(node) else { return [] }
            let children = elemChildren(node)
            guard idx < children.count else { return [] }
            node = children[idx]
            ancestors.append(node.childFrameTransform)
        }
        guard isContainer(node) else { return [] }
        let children = elemChildren(node)
        guard let lastIdx = path.last, lastIdx < children.count else { return [] }
        node = children[lastIdx]
    }
    let elem = node
    switch elem {
    case .text, .textPath, .group, .layer: return []
    default: break
    }
    // Apply transforms innermost-first: the element's own transform, then each
    // ancestor outward (layer last) — matching the painter's combined CTM.
    let chain: [Transform?] = [elem.transform] + ancestors.reversed()
    // A FIXED SCREEN SIZE (the Captain's ruling, 10-30 feel sitting): the
    // caller draws under the view transform, so the square is
    // `handleDrawSize / zoom` document units. A non-positive zoom is not a
    // view and draws at zoom 1.
    let size = handleDrawSize / (zoom > 0 ? zoom : 1)
    let half = size / 2
    var rects: [CGRect] = []
    // RESOLVED: a symbol instance measures its TARGET, so the resolver-less
    // form collapsed its four corners onto the document origin — the selection
    // BOX resolved while its handles sat in the corner of the canvas.
    for (px0, py0) in markPoints(elem, resolver ?? DocResolver(doc)) {
        var px = px0
        var py = py0
        for t in chain {
            if let t = t {
                (px, py) = t.applyPoint(px, py)
            }
        }
        rects.append(CGRect(x: px - half, y: py - half,
                            width: size, height: size))
    }
    return rects
}

private func drawSelectionOverlays(_ ctx: CGContext, _ doc: Document, _ keyObjectPath: ElementPath? = nil, zoom: CGFloat = 1) {
    // Built once for the whole overlay pass: a container's outline is the union
    // of its children, and a symbol instance child measures its TARGET.
    let overlayResolver = IdIndexResolver(index: rebuildIdIndex(doc))
    for es in doc.selection {
        let path = es.path
        guard !path.isEmpty else { continue }
        // The element-transform pass runs in its own `do` scope with a
        // `defer`ed restore: the two `guard`s below abandon the iteration
        // from the MIDDLE of the saved span, and a deferred restore covers
        // those paths as well as the fall-through (the Rust twin uses an
        // RAII CtxSaveGuard for the same reason — WEDGESTORM, 2026-07-25:
        // one leaked save per frame compounds the view transform on every
        // later repaint). The scope must END here rather than at the end of
        // the loop body: the handle pass below MUST draw in the popped
        // state (view transform only), never under the element transform.
        do {
            ctx.saveGState()
            defer { ctx.restoreGState() }
            var node: Element = .layer(doc.layers[path[0]])
            if path.count > 1 {
                applyTransform(ctx, doc.layers[path[0]].transform)
                for idx in path[1..<path.count - 1] {
                    let children = elemChildren(node)
                    node = children[idx]
                    switch node {
                    case .group(let g): applyTransform(ctx, g.transform)
                    case .layer(let l): applyTransform(ctx, l.transform)
                    // A wrapper's child is drawn under `W·M` (slice 3b).
                    case .live(.transformed): applyTransform(ctx, node.childFrameTransform)
                    default: break
                    }
                }
                guard let lastIdx = path.last else { continue }
                let children = elemChildren(node)
                guard lastIdx < children.count else { continue }
                node = children[lastIdx]
            }
            // Apply the selected element's own transform
            switch node {
            case .line(let v): applyTransform(ctx, v.transform)
            case .rect(let v): applyTransform(ctx, v.transform)
            case .ellipse(let v): applyTransform(ctx, v.transform)
            case .polyline(let v): applyTransform(ctx, v.transform)
            case .polygon(let v): applyTransform(ctx, v.transform)
            case .path(let v): applyTransform(ctx, v.transform)
            case .text(let v): applyTransform(ctx, v.transform)
            case .textPath(let v): applyTransform(ctx, v.transform)
            case .group(let v): applyTransform(ctx, v.transform)
            case .layer(let v): applyTransform(ctx, v.transform)
            case .live(let v): applyTransform(ctx, v.transform)
            }
            drawElementOverlay(ctx, node, kind: es.kind,
                               outlineScale: selectionOutlineScaleAtZoom(doc, path, zoom: zoom),
                               resolvedBy: overlayResolver)
            // Key-object indicator: thicker accent outline around the
            // element's bounds so the user can see which selected element
            // is currently the Align panel's key. Drawn on top of the
            // normal selection overlay so it never disappears.
            if let kp = keyObjectPath, kp == path,
               let b = resolvedBoundsWith(node, overlayResolver, { $0.bounds }) {
                ctx.setStrokeColor(selectionColor)
                ctx.setLineWidth(3.0)
                ctx.setLineDash(phase: 0, lengths: [])
                // Inflate by ~3pt so it sits visibly outside the normal
                // selection outline.
                ctx.addRect(CGRect(x: b.x - 3, y: b.y - 3,
                                   width: b.width + 6, height: b.height + 6))
                ctx.strokePath()
            }
        }
        // Control-point handles: a FIXED SCREEN size at element-transformed
        // positions, drawn under the VIEW (pan/zoom) transform only — the
        // element transform was restored above — so the element's transform
        // moves the handles but never scales the glyphs, and the rects and
        // their 1 px edge are divided by the zoom so the view does not either.
        let handleZoom = zoom > 0 ? zoom : 1
        ctx.setLineWidth(1.0 / handleZoom)
        ctx.setLineDash(phase: 0, lengths: [])
        ctx.setStrokeColor(selectionColor)
        for (i, r) in selectionHandleRects(doc, path, zoom: handleZoom, resolver: overlayResolver).enumerated() {
            ctx.setFillColor(es.kind.contains(i) ? selectionColor : .white)
            ctx.fill(r)
            ctx.setStrokeColor(selectionColor)
            ctx.stroke(r)
        }
    }
}

/// Map an NSEvent to a stable key name string used by tools'
/// `onKeyEvent` (matches the Rust/JS naming used by the cross-language
/// type tools: "ArrowLeft", "Backspace", "Escape", etc., otherwise the
/// raw character string).
func canonicalKeyName(_ event: NSEvent) -> String {
    let keyCode = event.keyCode
    switch keyCode {
    case 36: return "Enter"          // Return
    case 76: return "Enter"          // numeric keypad Enter
    case 51: return "Backspace"
    case 117: return "Delete"         // forward delete
    case 53: return "Escape"
    case 123: return "ArrowLeft"
    case 124: return "ArrowRight"
    case 125: return "ArrowDown"
    case 126: return "ArrowUp"
    case 115: return "Home"
    case 119: return "End"
    case 48: return "Tab"
    default:
        if let chars = event.charactersIgnoringModifiers, !chars.isEmpty {
            // Map control characters that some keyboards/layouts deliver
            // before the keyCode lookup hits.
            if chars == "\r" || chars == "\n" { return "Enter" }
            if chars == "\u{7F}" { return "Backspace" }
            if chars == "\u{F728}" { return "Delete" }
            if chars == "\u{1B}" { return "Escape" }
            return chars
        }
        return ""
    }
}

// MARK: - Canvas NSView for CoreGraphics drawing

/// An NSView that draws the document's elements using CoreGraphics.
/// Dispatches mouse/key events through the CanvasTool protocol.
class CanvasNSView: NSView {
    var document: Document = Document()
    /// Holds a double-click until its release (`CanvasClickOrder`).
    var clickOrder = CanvasClickOrder()
    /// Panel-selected artboard ids (ARTBOARDS.md §Selection
    /// semantics). Drives the accent-border pass. Set from outside
    /// by the SwiftUI wrapper / AppState.
    var artboardsPanelSelection: [String] = []
    var controller: Controller?
    /// The clipboard the context menu uses; a test gives its own.
    var pasteboard: NSPasteboard = .general
    var currentTool: Tool = .selection {
        didSet {
            guard oldValue != currentTool else { return }
            if let ctx = toolContext {
                let savedSelection = document.selection
                tools[oldValue]?.deactivate(ctx)
                // What the old tool says at its end (the pen: its layer takes no drawing).
                if let left = tools[oldValue] { handOffToolEvent(left, model: ctx.model) }
                tools[currentTool]?.activate(ctx)
                // Preserve selection across tool changes — selection-only,
                // non-undoable (OP_LOG.md §7/§8). Mirrors the tool-change
                // selection-restore unbracketed write in OCaml/Python.
                if document.selection != savedSelection {
                    let doc = CanvasNSView.rebuildForToolChangeSelectionRestore(
                        document, restoring: savedSelection)
                    controller?.model.setDocumentUnbracketed(doc, intent: .selection)
                }
            }
            window?.invalidateCursorRects(for: self)
        }
    }

    /// Rebuild the document for the tool-change selection restore: carry the
    /// FULL current document forward, changing ONLY the selection back to the
    /// value captured before the tool switch. Extracted as a pure seam so the
    /// "a tool switch must not drop artboards / document setup / print
    /// preferences / symbols" regression is testable without driving an NSView
    /// (see CanvasTests). Rebuilding the document from a subset of its fields
    /// via the designated `Document(...)` initializer silently defaulted every
    /// field the tool switch did not name — the class of bug the `.selection`
    /// intent teeth in `Model` catch — so this uses copy-with-selection
    /// semantics (`Document.replacing`) instead. The write it feeds is
    /// selection-only by construction. Mirrors the OCaml/Python tool-change
    /// selection-restore write.
    static func rebuildForToolChangeSelectionRestore(
        _ document: Document, restoring savedSelection: Selection
    ) -> Document {
        document.replacing(selection: savedSelection)
    }

    var onToolRead: (() -> Tool)?
    var onToolChange: ((Tool) -> Void)?
    var onFocus: (() -> Void)?
    var onOpenDialog: ((String, [String: Any]) -> Void)?
    /// Tool to restore when spacebar pass-through to Hand
    /// releases. nil when no Space-held pass-through is active. Per
    /// HAND_TOOL.md §Spacebar pass-through.
    var priorToolForSpacebar: Tool? = nil
    /// The key that is down and has taken the Zoom tool (``KeyLoan``).
    var keyLoan: KeyLoan? = nil
    /// A frame of the view's glide is asked for.
    private var glideFrameAsked = false

    // Tool system
    let tools: [Tool: CanvasTool] = createTools()

    // Blink timer that drives caret animation while a tool is editing.
    private var blinkTimer: Timer?

    /// Fingerprint of the state the last `draw` rendered. `updateNSView` uses it
    /// to repaint only when canvas-relevant state changed (SH-5). `nil` forces
    /// the first repaint. Interactive paths (gestures, tool overlays) invalidate
    /// directly via `needsDisplay`, independent of this gate.
    private var lastRenderSignature: CanvasRenderSignature?

    /// Recompute the render fingerprint from the current model / tool / chrome.
    /// `nil` when no model is attached (a detached view — always repaint).
    func currentRenderSignature() -> CanvasRenderSignature? {
        guard let model = controller?.model else { return nil }
        return CanvasRenderSignature(
            model: model,
            tool: onToolRead?() ?? currentTool,
            artboardsPanelSelection: artboardsPanelSelection)
    }

    /// Invalidate the canvas only if canvas-relevant state changed since the last
    /// render. A `nil` signature (no model) falls back to an unconditional
    /// repaint. Returns whether a repaint was requested (for tests).
    @discardableResult
    func repaintIfRenderStateChanged() -> Bool {
        guard let sig = currentRenderSignature() else {
            needsDisplay = true
            FifoLive.canvasRepaints += 1
            return true
        }
        if sig != lastRenderSignature {
            lastRenderSignature = sig
            needsDisplay = true
            FifoLive.canvasRepaints += 1
            return true
        }
        return false
    }

    override var isFlipped: Bool { true }

    // A level-2 harness finds the canvas by its identifier (`jas_canvas`,
    // set in `CanvasRepresentable`) and reads the view it has from its value,
    // the line `FifoView.report` writes. The canvas is an accessibility element
    // only under `--test-fifo`, so a normal launch's accessibility tree is
    // unchanged.
    override func isAccessibilityElement() -> Bool { FifoView.reportsToAccessibility }
    override func accessibilityRole() -> NSAccessibility.Role? {
        FifoView.reportsToAccessibility ? .group : super.accessibilityRole()
    }
    override func accessibilityValue() -> Any? {
        guard FifoView.reportsToAccessibility, let model = controller?.model else { return nil }
        return FifoView.report(model)
    }
    override var acceptsFirstResponder: Bool { true }

    /// Start a 265 ms timer that bumps `needsDisplay` while the active tool
    /// is editing — drives the caret blink animation. The timer is created
    /// lazily on first need and torn down once no tool is editing.
    private func ensureBlinkTimer() {
        if blinkTimer != nil { return }
        blinkTimer = Timer.scheduledTimer(withTimeInterval: 0.265, repeats: true) { [weak self] _ in
            guard let self = self else { return }
            if self.tools.values.contains(where: { $0.isEditing() }) {
                self.needsDisplay = true
                // The cursor-hide-when-idle override depends on elapsed
                // wall clock time, so refresh cursor rects on each tick
                // too — this is what flips the pointer to "none" once
                // the user has stopped moving the mouse.
                self.window?.invalidateCursorRects(for: self)
            } else {
                self.blinkTimer?.invalidate()
                self.blinkTimer = nil
            }
        }
    }

    override func resetCursorRects() {
        discardCursorRects()
        let tool = onToolRead?() ?? currentTool
        let resolved = resolvedCursor(for: tool)
        addCursorRect(bounds, cursor: resolved)
    }

    /// Resolve the active `NSCursor` for `tool`, consulting `cursorOverride()`
    /// through the shared `CanvasCursor` mapping table (Row 528). Preserves
    /// bespoke pen/pencil/eraser tool artwork when those YAML tools report
    /// their static `"crosshair"` default.
    private func resolvedCursor(for tool: Tool) -> NSCursor {
        if let override = tools[tool]?.cursorOverride() {
            let usesBespokeDefault: Bool = {
                switch tool {
                case .pen, .addAnchorPoint, .deleteAnchorPoint, .pencil, .pathEraser:
                    return override == "crosshair"
                default:
                    return false
                }
            }()
            if !usesBespokeDefault, let kind = CanvasCursor.kind(for: override) {
                return nsCursor(for: kind)
            }
        }
        return cursorForTool(tool)
    }

    func nsCursor(for kind: CanvasCursorKind) -> NSCursor {
        switch kind {
        case .arrow:            return NSCursor.arrow
        case .hollowArrow:      return makeArrowCursor(fill: .white, stroke: .black)
        case .hollowArrowPlus:  return makeInteriorSelectionCursor()
        case .crosshair:        return NSCursor.crosshair
        case .eyedropper:       return NSCursor.crosshair
        case .openHand:         return NSCursor.openHand
        case .closedHand:       return NSCursor.closedHand
        case .zoomIn:           return CanvasNSView.zoomInCursor
        case .zoomOut:          return CanvasNSView.zoomOutCursor
        case .move:             return CanvasNSView.moveCursor
        case .copy:             return NSCursor.dragCopy
        case .nwseResize:       return CanvasNSView.nwseResizeCursor
        case .neswResize:       return CanvasNSView.neswResizeCursor
        case .nsResize:         return NSCursor.resizeUpDown
        case .ewResize:         return NSCursor.resizeLeftRight
        case .rotate:           return CanvasNSView.rotateCursor
        case .ibeam:            return NSCursor.iBeam
        case .hidden:           return CanvasNSView.hiddenCursor
        }
    }

    /// Last canonical cursor override observed on this view; used to
    /// invalidate AppKit cursor rects only when the active tool's cursor
    /// actually changes.
    private var lastResolvedCursorOverride: String?
    private var lastMouseLocationInView: NSPoint?
    private var isPointerDragging = false

    private func refreshCursorIfNeeded() {
        let tool = onToolRead?() ?? currentTool
        let next = tools[tool]?.cursorOverride()
        if next != lastResolvedCursorOverride {
            lastResolvedCursorOverride = next
            window?.invalidateCursorRects(for: self)
        }
    }

    /// A 1×1 fully-transparent cursor used to "hide" the pointer over the
    /// text being edited without dropping out of the cursor-rect system.
    static let hiddenCursor: NSCursor = {
        let img = NSImage(size: NSSize(width: 1, height: 1))
        return NSCursor(image: img, hotSpot: .zero)
    }()

    /// Custom 4-way move cursor for Artboard interior hover / drag.
    static let moveCursor: NSCursor = {
        let size = NSSize(width: 24, height: 24)
        let image = NSImage(size: size, flipped: true) { _ in
            let path = NSBezierPath()
            // Horizontal shaft + arrowheads
            path.move(to: NSPoint(x: 4, y: 12))
            path.line(to: NSPoint(x: 20, y: 12))
            path.move(to: NSPoint(x: 7, y: 9))
            path.line(to: NSPoint(x: 4, y: 12))
            path.line(to: NSPoint(x: 7, y: 15))
            path.move(to: NSPoint(x: 17, y: 9))
            path.line(to: NSPoint(x: 20, y: 12))
            path.line(to: NSPoint(x: 17, y: 15))
            // Vertical shaft + arrowheads
            path.move(to: NSPoint(x: 12, y: 4))
            path.line(to: NSPoint(x: 12, y: 20))
            path.move(to: NSPoint(x: 9, y: 7))
            path.line(to: NSPoint(x: 12, y: 4))
            path.line(to: NSPoint(x: 15, y: 7))
            path.move(to: NSPoint(x: 9, y: 17))
            path.line(to: NSPoint(x: 12, y: 20))
            path.line(to: NSPoint(x: 15, y: 17))
            NSColor.white.setStroke()
            path.lineWidth = 3.2
            path.stroke()
            NSColor.black.setStroke()
            path.lineWidth = 1.6
            path.stroke()
            return true
        }
        return NSCursor(image: image, hotSpot: NSPoint(x: 12, y: 12))
    }()

    /// Custom diagonal resize cursor (NW-SE when `nwse == true`, NE-SW otherwise).
    private static func makeDiagonalResizeCursor(nwse: Bool) -> NSCursor {
        let size = NSSize(width: 24, height: 24)
        let image = NSImage(size: size, flipped: true) { _ in
            let p1 = nwse ? NSPoint(x: 5, y: 5) : NSPoint(x: 19, y: 5)
            let p2 = nwse ? NSPoint(x: 19, y: 19) : NSPoint(x: 5, y: 19)
            let path = NSBezierPath()
            path.move(to: p1)
            path.line(to: p2)
            if nwse {
                path.move(to: NSPoint(x: 5, y: 11))
                path.line(to: p1)
                path.line(to: NSPoint(x: 11, y: 5))
                path.move(to: NSPoint(x: 19, y: 13))
                path.line(to: p2)
                path.line(to: NSPoint(x: 13, y: 19))
            } else {
                path.move(to: NSPoint(x: 13, y: 5))
                path.line(to: p1)
                path.line(to: NSPoint(x: 19, y: 11))
                path.move(to: NSPoint(x: 5, y: 13))
                path.line(to: p2)
                path.line(to: NSPoint(x: 11, y: 19))
            }
            NSColor.white.setStroke()
            path.lineWidth = 3.2
            path.stroke()
            NSColor.black.setStroke()
            path.lineWidth = 1.6
            path.stroke()
            return true
        }
        return NSCursor(image: image, hotSpot: NSPoint(x: 12, y: 12))
    }

    static let nwseResizeCursor: NSCursor = makeDiagonalResizeCursor(nwse: true)
    static let neswResizeCursor: NSCursor = makeDiagonalResizeCursor(nwse: false)

    /// Beside a corner of the box with handles, where a drag turns: a bent arrow
    /// with a head at each end. The web app's is `ROTATE_CSS`.
    static let rotateCursor: NSCursor = {
        let image = NSImage(size: NSSize(width: 22, height: 22), flipped: true) { _ in
            let path = NSBezierPath()
            path.appendArc(withCenter: NSPoint(x: 11, y: 12.3), radius: 7.5, startAngle: 159, endAngle: 21)
            for ends in [[(1.5, 11.5), (4, 15.5), (7.5, 12.5)], [(14.5, 12.5), (18, 15.5), (20.5, 11.5)]] {
                path.move(to: NSPoint(x: ends[0].0, y: ends[0].1))
                for p in ends.dropFirst() { path.line(to: NSPoint(x: p.0, y: p.1)) }
            }
            path.lineCapStyle = .round
            for (color, width) in [(NSColor.white, 4.0), (NSColor.black, 1.6)] {
                color.setStroke()
                path.lineWidth = width
                path.stroke()
            }
            return true
        }
        return NSCursor(image: image, hotSpot: NSPoint(x: 11, y: 11))
    }()

    /// Custom magnifier cursor with `+` (`plus == true`) or `−` (`plus == false`).
    private static func makeZoomCursor(plus: Bool) -> NSCursor {
        let size = NSSize(width: 24, height: 24)
        let image = NSImage(size: size, flipped: true) { _ in
            let lens = NSBezierPath(ovalIn: NSRect(x: 3, y: 3, width: 13, height: 13))
            NSColor.white.withAlphaComponent(0.85).setFill()
            lens.fill()
            let stroke = NSBezierPath()
            stroke.append(lens)
            stroke.move(to: NSPoint(x: 14, y: 14))
            stroke.line(to: NSPoint(x: 20, y: 20))
            // Minus bar
            stroke.move(to: NSPoint(x: 6.5, y: 9.5))
            stroke.line(to: NSPoint(x: 12.5, y: 9.5))
            if plus {
                stroke.move(to: NSPoint(x: 9.5, y: 6.5))
                stroke.line(to: NSPoint(x: 9.5, y: 12.5))
            }
            NSColor.white.setStroke()
            stroke.lineWidth = 3.0
            stroke.stroke()
            NSColor.black.setStroke()
            stroke.lineWidth = 1.6
            stroke.stroke()
            return true
        }
        return NSCursor(image: image, hotSpot: NSPoint(x: 9.5, y: 9.5))
    }

    static let zoomInCursor: NSCursor = makeZoomCursor(plus: true)
    static let zoomOutCursor: NSCursor = makeZoomCursor(plus: false)

    private func cursorForTool(_ tool: Tool) -> NSCursor {
        switch tool {
        case .selection:
            return NSCursor.arrow
        case .partialSelection:
            return makeArrowCursor(fill: .white, stroke: .black)
        case .interiorSelection:
            return makeInteriorSelectionCursor()
        case .pen:
            return makePenCursor()
        case .addAnchorPoint:
            return makeAddAnchorPointCursor()
        case .deleteAnchorPoint:
            return makeDeleteAnchorPointCursor()
        case .pencil:
            return makePencilCursor()
        case .pathEraser:
            return makePathEraserCursor()
        case .typeTool:
            return makeTypeCursor()
        case .typeOnPath:
            return makeTypeOnPathCursor()
        case .hand:
            return NSCursor.openHand
        case .zoom:
            return CanvasNSView.zoomInCursor
        default:
            return NSCursor.crosshair
        }
    }

    private func makeArrowCursor(fill: NSColor, stroke: NSColor) -> NSCursor {
        let size = NSSize(width: 24, height: 24)
        let image = NSImage(size: size, flipped: true) { rect in
            let path = NSBezierPath()
            path.move(to: NSPoint(x: 4, y: 1))
            path.line(to: NSPoint(x: 4, y: 19))
            path.line(to: NSPoint(x: 8, y: 15))
            path.line(to: NSPoint(x: 12, y: 22))
            path.line(to: NSPoint(x: 15, y: 20))
            path.line(to: NSPoint(x: 11, y: 13))
            path.line(to: NSPoint(x: 16, y: 13))
            path.close()
            fill.setFill()
            path.fill()
            stroke.setStroke()
            path.lineWidth = 1
            path.stroke()
            return true
        }
        return NSCursor(image: image, hotSpot: NSPoint(x: 4, y: 1))
    }

    private func makeInteriorSelectionCursor() -> NSCursor {
        let size = NSSize(width: 24, height: 24)
        let image = NSImage(size: size, flipped: true) { rect in
            let path = NSBezierPath()
            path.move(to: NSPoint(x: 4, y: 1))
            path.line(to: NSPoint(x: 4, y: 19))
            path.line(to: NSPoint(x: 8, y: 15))
            path.line(to: NSPoint(x: 12, y: 22))
            path.line(to: NSPoint(x: 15, y: 20))
            path.line(to: NSPoint(x: 11, y: 13))
            path.line(to: NSPoint(x: 16, y: 13))
            path.close()
            NSColor.white.setFill()
            path.fill()
            NSColor.black.setStroke()
            path.lineWidth = 1
            path.stroke()
            // Plus sign
            let plus = NSBezierPath()
            plus.move(to: NSPoint(x: 17, y: 20))
            plus.line(to: NSPoint(x: 23, y: 20))
            plus.move(to: NSPoint(x: 20, y: 17))
            plus.line(to: NSPoint(x: 20, y: 23))
            NSColor.black.setStroke()
            plus.lineWidth = 2
            plus.stroke()
            return true
        }
        return NSCursor(image: image, hotSpot: NSPoint(x: 4, y: 1))
    }

    /// Load a 32×32 PNG from `assets/icons/<name>.png`, scale it down to a
    /// 16-pt @2x Retina cursor, and return an NSCursor with the given
    /// hot spot. Returns `fallback` if the file cannot be located.
    private func loadCursor(_ name: String, hotSpot: NSPoint, fallback: NSCursor) -> NSCursor {
        let bundle = Bundle.main
        let cwd = FileManager.default.currentDirectoryPath
        let rel = "assets/icons/\(name).png"
        let candidates: [String] = [
            (cwd as NSString).appendingPathComponent(rel),
            (cwd as NSString).appendingPathComponent("../\(rel)"),
            bundle.resourcePath.map { ($0 as NSString).appendingPathComponent(rel) },
            bundle.path(forResource: name, ofType: "png"),
        ].compactMap { $0 }
        for path in candidates {
            if let orig = NSImage(contentsOfFile: path) {
                // Draw at 32×32 pixels, set size to 16×16 points for @2x Retina.
                let pixelSize = NSSize(width: 32, height: 32)
                let image = NSImage(size: pixelSize)
                image.lockFocus()
                orig.draw(in: NSRect(origin: .zero, size: pixelSize),
                          from: NSRect(origin: .zero, size: orig.size),
                          operation: .sourceOver, fraction: 1.0)
                image.unlockFocus()
                image.size = NSSize(width: 16, height: 16)
                return NSCursor(image: image, hotSpot: hotSpot)
            }
        }
        return fallback
    }

    private func makePenCursor() -> NSCursor {
        loadCursor("pen tool", hotSpot: NSPoint(x: 1, y: 1), fallback: NSCursor.crosshair)
    }

    private func makeAddAnchorPointCursor() -> NSCursor {
        loadCursor("add anchor point", hotSpot: NSPoint(x: 1, y: 1), fallback: NSCursor.crosshair)
    }

    private func makePencilCursor() -> NSCursor {
        loadCursor("pencil tool", hotSpot: NSPoint(x: 1, y: 15), fallback: NSCursor.crosshair)
    }

    private func makePathEraserCursor() -> NSCursor {
        loadCursor("path eraser tool", hotSpot: NSPoint(x: 1, y: 15), fallback: NSCursor.crosshair)
    }

    private func makeTypeCursor() -> NSCursor {
        loadCursor("type cursor", hotSpot: NSPoint(x: 8, y: 8), fallback: NSCursor.iBeam)
    }

    private func makeTypeOnPathCursor() -> NSCursor {
        loadCursor("type on a path cursor", hotSpot: NSPoint(x: 8, y: 6), fallback: NSCursor.iBeam)
    }

    private func makeDeleteAnchorPointCursor() -> NSCursor {
        loadCursor("delete anchor point", hotSpot: NSPoint(x: 1, y: 1), fallback: NSCursor.crosshair)
    }

    var activeTool: CanvasTool {
        let tool = onToolRead?() ?? currentTool
        // Force-unwrap would crash for any Tool case that ``createTools``
        // doesn't yet register (Hand / Zoom / Scale / Rotate / Shear /
        // MagicWand / Paintbrush / BlobBrush / Artboard / Eyedropper as
        // of 2026-05). Spacebar activates Hand, so an accidental Space
        // would brick the canvas. Fall back to the always-registered
        // selection tool — the chosen tool simply won't act, matching
        // the per-tool-omission contract documented on createTools.
        return tools[tool] ?? tools[.selection]!
    }

    var toolContext: ToolContext? {
        guard let controller = controller else { return nil }
        return ToolContext(
            model: controller.model,
            controller: controller,
            hitTestSelection: { [weak self] pos in self?.hitTestSelection(pos) ?? false },
            hitTestHandle: { [weak self] pos in self?.hitTestHandle(pos) },
            hitTestText: { [weak self] pos in self?.hitTestText(pos) },
            hitTestPathCurve: { [weak self] x, y in self?.hitTestPathCurve(x, y) },
            requestUpdate: { [weak self] in self?.needsDisplay = true },
            drawElementOverlay: { [weak self] ctx, elem, kind in
                let doc = self?.controller?.document ?? Document()
                drawElementOverlay(ctx, elem, kind: kind,
                                   resolvedBy: IdIndexResolver(index: rebuildIdIndex(doc)))
            }
        )
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for area in trackingAreas { removeTrackingArea(area) }
        addTrackingArea(NSTrackingArea(
            rect: bounds,
            options: [.mouseMoved, .activeInKeyWindow, .inVisibleRect],
            owner: self, userInfo: nil
        ))
    }

    /// The resolver that a paint of the document reads references through.
    private func installCanvasRefResolver() {
        if let model = controller?.model {
            setCanvasRefResolver(IdIndexResolver(
                index: model.idIndex,
                identity: recomputeIdentity(owner: model.recomputeIdentity,
                                            generation: model.generation)))
            // Phase 4c: epoch the reference-geometry recompute cache off the
            // Model's generation (cleared on any edit / undo / redo), so
            // no-edit repaints reuse the cached target geometry. Per-app perf
            // cache; no behavior change (gated by a per-hit assert that
            // cached == fresh in LiveElement.swift).
            setRecomputeCacheEpoch(owner: model.recomputeIdentity, generation: model.generation)
        } else {
            setCanvasRefResolver(RebuildResolver(document: document))
        }
    }

    /// Layers 2 and 3: the picture itself, the artboards' fills and the elements.
    /// `onPasteboard` says that the pasteboard lies under it already.
    private func drawDrawing(_ ctx: CGContext, cullDirtyDoc: CGRect?, docToDevice: CGAffineTransform,
                             onPasteboard: Bool = true) {
        // Layer 2: artboard fills (list order, later wins overlaps).
        drawArtboardFills(ctx, document)
        // Layer 3: document element tree. In mask-isolation mode
        // (OPACITY.md §Preview interactions), render only the mask
        // subtree of the isolated element — everything else on the
        // canvas is hidden until the user exits isolation.
        // Culling is active only across this pass.
        withCanvasCull(dirtyDoc: cullDirtyDoc, docToDevice: docToDevice) {
            let isolationPath = controller?.model.maskIsolationPath
            if let path = isolationPath,
               let mask = document.getElement(path).mask {
                drawElement(ctx, mask.subtreeElement)
            } else {
                // Row 192 B1 (OPACITY.md §Page-level items; the Rust walks'
                // `emit_layers` / `draw_page_layers`): an isolated page draws its
                // layers in ONE transparency layer, which composites onto the
                // artboard fills once, so a blended layer never blends with them.
                // Row 209 (AMENDMENT A7): a knockout page draws each top-level
                // layer as one child of a knockout group (`drawKnockoutLayers`),
                // inside the isolated layer when both are set.
                let isolatedPage = document.documentSetup.pageIsolatedBlending
                if isolatedPage { beginLayer(ctx) }
                if document.documentSetup.pageKnockoutGroup {
                    // B0 is what the target holds when the group opens: the
                    // pasteboard and the artboard fills, re-emitted (CoreGraphics
                    // cannot read the window's pixels back); transparent inside
                    // the isolated layer.
                    let view = CGAffineTransform(translationX: CGFloat(controller?.model.viewOffsetX ?? 0),
                                                 y: CGFloat(controller?.model.viewOffsetY ?? 0))
                        .scaledBy(x: CGFloat(controller?.model.zoomLevel ?? 1),
                                  y: CGFloat(controller?.model.zoomLevel ?? 1))
                    let backdrop: ((CGContext) -> Void)? = isolatedPage ? nil : { [bounds, document] c in
                        if onPasteboard {
                            c.saveGState()
                            c.concatenate(view.inverted())
                            c.setFillColor(canvasBackgroundColor)
                            c.fill(bounds)
                            c.restoreGState()
                        }
                        drawArtboardFills(c, document)
                    }
                    drawKnockoutLayers(ctx, document.layers, backdrop: backdrop)
                } else {
                    for layer in document.layers {
                        drawElement(ctx, .layer(layer))
                    }
                }
                if isolatedPage { ctx.endTransparencyLayer() }
            }
        }
    }

    /// The colour of the drawing at a point of the canvas: what the artboards and
    /// the elements show there on white paper, without the handles, borders and
    /// names around them. Nil where nothing is drawn. Twin of Rust's
    /// `AppState::drawn_color_at`.
    func drawnColor(at pt: NSPoint) -> Color? {
        guard let model = controller?.model, let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        var px = [UInt8](repeating: 0, count: 4)
        let drawn = px.withUnsafeMutableBytes { bytes -> Bool in
            guard let ctx = CGContext(data: bytes.baseAddress, width: 1, height: 1, bitsPerComponent: 8,
                                      bytesPerRow: 4, space: space,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            // The canvas counts downwards, and this one pixel of it is ours.
            ctx.translateBy(x: 0, y: 1)
            ctx.scaleBy(x: 1, y: -1)
            ctx.translateBy(x: -floor(pt.x), y: -floor(pt.y))
            NSGraphicsContext.saveGraphicsState()
            defer { NSGraphicsContext.restoreGraphicsState() }
            NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
            installCanvasBrushRegistry(from: model)
            let prior = _currentRefResolver
            defer { setCanvasRefResolver(prior) }
            installCanvasRefResolver()
            ctx.translateBy(x: CGFloat(model.viewOffsetX), y: CGFloat(model.viewOffsetY))
            ctx.scaleBy(x: CGFloat(model.zoomLevel), y: CGFloat(model.zoomLevel))
            drawDrawing(ctx, cullDirtyDoc: nil, docToDevice: ctx.ctm, onPasteboard: false)
            return true
        }
        guard drawn, px[3] > 0 else { return nil }
        let part = { (c: UInt8) in min(1, (Double(c) + 255 - Double(px[3])) / 255) }
        return Color.rgb(r: part(px[0]), g: part(px[1]), b: part(px[2]), a: 1)
    }

    /// The Eyedropper's click with Shift and without Option: the colour of the
    /// drawing at the point becomes the fill or the stroke, whichever is on top.
    /// True when the press was that and no one else may have it.
    private func pickDrawnColor(at pt: NSPoint, shift: Bool, alt: Bool) -> Bool {
        guard currentTool == .eyedropper, shift, !alt, let model = controller?.model else { return false }
        if let color = drawnColor(at: pt) {
            ColorPanel.setActiveColor(color, model: model)
            model.panelStateVersion &+= 1
        }
        return true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        // Brush registry for THIS paint, mirroring Rust's render(). Without
        // it every brushed path renders as a plain stroke — see
        // `installCanvasBrushRegistry`.
        if let model = controller?.model { installCanvasBrushRegistry(from: model) }
        // Layer 1: pasteboard (canvas background). Medium gray; the
        // artboard fills draw white over it so the artboard reads as
        // "paper on a layout table." Filled in screen-space before the
        // view transform so it covers the viewport regardless of zoom
        // and pan. Per ZOOM_TOOL.md §Anchor and clamp math.
        ctx.setFillColor(canvasBackgroundColor)
        ctx.fill(bounds)
        askForGlideFrame()
        // Sync model viewport size with the current canvas bounds.
        // First-time viewport syncs re-center on the active artboard
        // (the construction-time default 888x900 is replaced).
        if let model = controller?.model {
            let cw = Double(bounds.width)
            let ch = Double(bounds.height)
            if cw > 0 && ch > 0 {
                let wasDefault = abs(model.viewportW - 888.0) < 0.5
                    && abs(model.viewportH - 900.0) < 0.5
                // Dedupe: @Published fires on every assignment, even
                // when the new value equals the old. Without these
                // guards, every canvas redraw publishes a Model
                // change, which re-renders every panel that observes
                // the model — and that re-render mid-gesture resets
                // SwiftUI's tap counter, breaking double-click on
                // library swatches.
                if model.viewportW != cw { model.viewportW = cw }
                if model.viewportH != ch { model.viewportH = ch }
                if wasDefault {
                    model.centerViewOnCurrentArtboard(
                        artboardsPanelSelection: artboardsPanelSelectionIds(model))
                }
            }
        }
        // Apply view transform: zoom + pan. Layers 2-9 draw in
        // document coordinates; the canvas context translates them
        // into screen pixels. Tool overlay is drawn AFTER restoring
        // the identity transform because tool-state coords are
        // already in screen-pixel space.
        ctx.saveGState()
        if let model = controller?.model {
            ctx.translateBy(x: CGFloat(model.viewOffsetX),
                            y: CGFloat(model.viewOffsetY))
            ctx.scaleBy(x: CGFloat(model.zoomLevel),
                        y: CGFloat(model.zoomLevel))
        }
        // SH-4: capture the doc→device CTM (with backing scale) now, while the
        // context is at pure doc space, and convert the incoming dirtyRect
        // (view points) into doc space. `draw` already fills the whole `bounds`
        // background, but the Layer-3 document pass below skips elements whose
        // doc extent misses this rect — respecting a partial dirtyRect (a) and,
        // when the dirtyRect is the full bounds, culling to the visible viewport
        // (b). Disabled (nil) when no model / degenerate zoom.
        let docToDevice = ctx.ctm
        var cullDirtyDoc: CGRect? = nil
        if let model = controller?.model, model.zoomLevel != 0 {
            // Screen(view-point) → doc with the SAME formula the tools use
            // (mouseDown: doc = (view - offset) / zoom) — no transform-composition
            // convention to get wrong.
            let z = model.zoomLevel
            let ox = model.viewOffsetX, oy = model.viewOffsetY
            let x0 = (Double(dirtyRect.minX) - ox) / z
            let y0 = (Double(dirtyRect.minY) - oy) / z
            let x1 = (Double(dirtyRect.maxX) - ox) / z
            let y1 = (Double(dirtyRect.maxY) - oy) / z
            cullDirtyDoc = CGRect(x: min(x0, x1), y: min(y0, y1),
                                  width: abs(x1 - x0), height: abs(y1 - y0))
        }
        // Install the reference resolver so live by-id references resolve and
        // display (REFERENCE_GRAPH.md §2.4 Phase 4b). Reads the Model's
        // already-built persistent id->element index (an O(log n)-lookup map
        // carried with the snapshot) instead of rebuilding it per paint — the
        // Model's gate guarantees that index equals rebuildIdIndex(document),
        // so resolve() results are unchanged. Falls back to a per-paint
        // RebuildResolver when no Model is attached (e.g. detached views).
        // Restored after the selection overlays, which also evaluate live
        // geometry.
        let priorRefResolver = _currentRefResolver
        // AMBIENT-CONTEXT AUDIT 2026-08-04 — restored by the CALLER below, not
        // by scope, and left that way DELIBERATELY.
        //
        // Rust guards every ambient context with `Drop` (`DocGuard`,
        // `RefIndexGuard`), and this port already carries the same shape for the
        // document: `DocPrimitives.DocRegistration`, whose comment says it
        // "Matches the DocGuard RAII pattern from the Rust port". This site is
        // the one that does not, so the class that produced CACHEEPOCH — "some
        // other caller runs before/after me" treated as an invariant when it is
        // a habit — is structurally possible here and nowhere else in the port.
        //
        // MEASURED, not assumed: it does not bite today. The only `return`
        // between here and the restore is inside a nested closure, so no path
        // leaks a live resolver.
        //
        // NOT converted to `defer`, and the reason is the trap: `defer` fires at
        // SCOPE END, which is after `ctx.restoreGState()` and the screen-space
        // tool-overlay pass. The explicit call fires BEFORE them, deliberately —
        // "now the live-evaluating passes are done". A bare `defer` silently
        // hands those later passes the model's resolver instead of the prior
        // one. Scoping it correctly means wrapping ~65 lines of paint code in a
        // `do { }` and re-indenting them, and the visual result of this function
        // has no test. A latent hazard is not worth a blind edit to untested
        // paint code; it IS worth the next reader not having to re-derive this.
        installCanvasRefResolver()
        drawDrawing(ctx, cullDirtyDoc: cullDirtyDoc, docToDevice: docToDevice)
        // Layer 4: fade overlay (dims regions outside any artboard).
        drawFadeOverlay(ctx, document, bounds: bounds)
        // Layer 5: artboard borders.
        drawArtboardBorders(ctx, document)
        // Layer 5b: bleed guide rectangles (PRINT.md §1A).
        drawBleedGuides(ctx, document)
        // Layer 6: accent border for panel-selected artboards.
        drawArtboardAccent(ctx, document, selectedIds: artboardsPanelSelection)
        // Layer 7: artboard labels above top-left corner.
        drawArtboardLabels(ctx, document)
        // Layer 8: per-artboard display marks.
        drawArtboardDisplayMarks(ctx, document)
        // Layer 9: selection overlays.
        let keyObjectPath: ElementPath? = {
            guard let model = controller?.model,
                  let dict = model.stateStore.get("align_key_object_path") as? [String: Any],
                  let rawArr = dict["__path__"] as? [Any]
            else { return nil }
            let arr = rawArr.compactMap { jsonInt($0) }
            return arr.count == rawArr.count ? arr : nil
        }()
        drawSelectionOverlays(ctx, document, keyObjectPath,
                              zoom: CGFloat(controller?.model.zoomLevel ?? 1))
        // Restore the prior resolver now the live-evaluating passes are done.
        setCanvasRefResolver(priorRefResolver)
        ctx.restoreGState()
        // Active tool overlay (screen-space, post-transform).
        // YamlTool's marquee rect is stored in screen coords so it
        // renders here; TypeTool converts its doc-space caret into
        // screen-space inside its own drawOverlay.
        if let toolCtx = toolContext {
            // What is selected NOW: an event, or a click in the Artboards panel, may
            // have changed it since the tool was handed it (row 643).
            activeTool.setDocumentFacts(artboardToolFacts(toolCtx.model))
            activeTool.drawOverlay(toolCtx, ctx)
        }
        // SH-5: record what this paint rendered so the next updateNSView can
        // skip a redundant repaint. Also refreshes the fingerprint after direct
        // (gesture / tool-overlay) invalidations that bypass updateNSView.
        lastRenderSignature = currentRenderSignature()
    }

    // MARK: - Hit tests

    private func hitTestSelection(_ pos: NSPoint) -> Bool {
        for es in document.selection {
            let elem = document.getElement(es.path)
            let cps = elem.controlPointPositions
            for (i, (px, py)) in cps.enumerated() {
                if es.kind.contains(i) {
                    if abs(pos.x - px) <= hitRadius && abs(pos.y - py) <= hitRadius {
                        return true
                    }
                }
            }
        }
        return false
    }

    private func hitTestHandle(_ pos: NSPoint) -> (path: ElementPath, anchorIdx: Int, handleType: String)? {
        for es in document.selection {
            let elem = document.getElement(es.path)
            guard case .path(let v) = elem else { continue }
            for cpIdx in es.kind.toSorted(total: elem.controlPointCount).toArray() {
                let (hIn, hOut) = pathHandlePositions(v.d, anchorIdx: cpIdx)
                if let (hx, hy) = hIn {
                    if abs(pos.x - hx) <= hitRadius && abs(pos.y - hy) <= hitRadius {
                        return (es.path, cpIdx, "in")
                    }
                }
                if let (hx, hy) = hOut {
                    if abs(pos.x - hx) <= hitRadius && abs(pos.y - hy) <= hitRadius {
                        return (es.path, cpIdx, "out")
                    }
                }
            }
        }
        return nil
    }

    private func hitTestText(_ pos: NSPoint) -> (ElementPath, Text)? {
        for (li, layer) in document.layers.enumerated() {
            for (ci, child) in layer.children.enumerated() {
                if case .text(let v) = child {
                    let (bx, by, bw, bh) = v.bounds
                    if pos.x >= bx && pos.x <= bx + bw && pos.y >= by && pos.y <= by + bh {
                        return ([li, ci], v)
                    }
                }
            }
        }
        return nil
    }

    private func hitTestPathCurve(_ x: Double, _ y: Double) -> (ElementPath, Element)? {
        JasLib.hitTestPathCurve(in: document, x: x, y: y, zoom: toolContext?.model.zoomLevel ?? 1)
    }

    // MARK: - Event dispatch

    /// Intercept Cmd-key shortcuts BEFORE the menu's keyboardShortcut
    /// handlers fire. SwiftUI registers Paste / Cut / Copy / Select All
    /// / Undo / Redo as system key equivalents, so without this
    /// override Cmd+V (etc.) hits JasCommands directly even when the
    /// active type tool has an editing session — the user pressing
    /// Cmd+V to paste at the caret instead got a *new* text element
    /// dropped on the canvas. Returning true here consumes the event
    /// before it reaches the menu.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard let ctx = toolContext, activeTool.capturesKeyboard() else {
            return super.performKeyEquivalent(with: event)
        }
        let key = canonicalKeyName(event)
        let mods = KeyMods(
            shift: event.modifierFlags.contains(.shift),
            ctrl: event.modifierFlags.contains(.control),
            alt: event.modifierFlags.contains(.option),
            cmd: event.modifierFlags.contains(.command)
        )
        // Only steal the event when the tool would actually handle it;
        // otherwise let the menu shortcut fire as usual.
        if activeTool.onKeyEvent(ctx, key, mods) {
            ensureBlinkTimer()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    override func keyDown(with event: NSEvent) {
        // A dialog that a key opens in the tool goes to the app, as a pointer event's does.
        defer { if let model = controller?.model { handOffToolEvent(activeTool, model: model) } }
        // The Gradient eyedropper's armed pick takes an Escape FIRST, and
        // nothing else sees it (row 198; the engine's key door and the web).
        if canonicalKeyName(event) == "Escape", let model = controller?.model,
           gradientStopPickEscapeIntercept(store: model.stateStore) {
            return
        }
        // If the active tool is in an editing session, route ALL key events
        // (including shortcuts that would otherwise hit global handlers) to
        // it first. This is the "captures keyboard" path used by the type
        // tools' in-place editor.
        if let ctx = toolContext, activeTool.capturesKeyboard() {
            let key = canonicalKeyName(event)
            let mods = KeyMods(
                shift: event.modifierFlags.contains(.shift),
                ctrl: event.modifierFlags.contains(.control),
                alt: event.modifierFlags.contains(.option),
                cmd: event.modifierFlags.contains(.command)
            )
            if activeTool.onKeyEvent(ctx, key, mods) {
                ensureBlinkTimer()
                return
            }
        }
        // A tool that CLAIMS the key (`claims_keys`: the Artboard tool's
        // Delete, ARTBOARD_TOOL.md §Delete behavior) takes it, and its handler
        // owns the fall-through to `delete_selection`. It runs on its own
        // store, so it is handed the Artboards panel's selection.
        if let ctx = toolContext {
            let key = canonicalKeyName(event)
            if activeTool.claimsKey(key) {
                activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
                let mods = KeyMods(
                    shift: event.modifierFlags.contains(.shift),
                    ctrl: event.modifierFlags.contains(.control),
                    alt: event.modifierFlags.contains(.option),
                    cmd: event.modifierFlags.contains(.command)
                )
                if activeTool.onKeyEvent(ctx, key, mods) { return }
            }
        }
        if let ctx = toolContext, activeTool.onKey(ctx, keyCode: event.keyCode) {
            return
        }
        // Nudge (actions.yaml nudge_selection): an arrow, or Shift with one,
        // takes the engine's key order (`routeKey`; a tool editing text took
        // it above), and its shortcuts.yaml binding runs as the menu would.
        // With nothing selected the key falls through.
        if let model = controller?.model,
           !event.modifierFlags.contains(.command), !event.modifierFlags.contains(.control) {
            let key = canonicalKeyName(event)
            if key.hasPrefix("Arrow") {
                let mods = KeyMods(shift: event.modifierFlags.contains(.shift),
                                   ctrl: false, alt: event.modifierFlags.contains(.option))
                if case .action(let cmd) = routeKey(key, mods, toolTakes: { [activeTool] in
                       activeTool.capturesKeyboard() || activeTool.claimsKey($0) }),
                   !model.document.selection.isEmpty {
                    LayersPanel.dispatchYamlAction(cmd.action, model: model,
                                                   params: cmd.params.mapValues(\.json))
                    needsDisplay = true
                    return
                }
            }
        }
        guard let chars = event.charactersIgnoringModifiers else {
            super.keyDown(with: event)
            return
        }
        let hasCmd = event.modifierFlags.contains(.command)
        let hasShift = event.modifierFlags.contains(.shift)
        if hasCmd && chars.lowercased() == "z" {
            // The action's YAML (`doc.op: {op: undo|redo}`), as the menu runs
            // it (STATUS-jas item 36).
            if let model = controller?.model {
                LayersPanel.dispatchYamlAction(hasShift ? "redo" : "undo", model: model)
                needsDisplay = true
            }
            return
        }
        switch chars {
        case "\u{7F}", "\u{F728}":  // Backspace, Forward Delete
            performDeleteSelection()
        case "\u{1B}":  // Escape
            // OPACITY.md §Preview interactions: Escape exits mask-isolation
            // first (if active); then mask-editing back to content-mode.
            // Otherwise give the ACTIVE TOOL's on_keydown a crack — this is how
            // every tool cancels an in-progress gesture (scale/rotate/shear,
            // pen, rect, lasso, ...). onKeyEvent is otherwise only reached on
            // the capturesKeyboard path (type tools), so without this Escape
            // never reaches a non-type tool's on_keydown and an in-flight
            // gesture can't be cancelled.
            if let model = controller?.model {
                if model.maskIsolationPath != nil {
                    model.maskIsolationPath = nil
                } else if case .mask = model.editingTarget {
                    model.editingTarget = .content
                } else if let ctx = toolContext, activeTool.onKeyEvent(ctx, "Escape", KeyMods(
                    shift: event.modifierFlags.contains(.shift),
                    ctrl: event.modifierFlags.contains(.control),
                    alt: event.modifierFlags.contains(.option),
                    cmd: event.modifierFlags.contains(.command))) {
                    // active tool consumed Escape (in-progress gesture cancel)
                } else {
                    super.keyDown(with: event)
                }
            } else {
                super.keyDown(with: event)
            }
        default:
            switch chars {
            case "d", "D":
                // The action `workspace/shortcuts.yaml` names (row 783).
                if let model = controller?.model { LayersPanel.dispatchYamlAction("reset_fill_stroke", model: model) }
            case "x":
                // Toggle fillOnTop
                if !hasCmd {
                    // As a click on the other square: the store too, where a tool and
                    // a panel's click read it (row 364).
                    if let model = controller?.model { fillStrokeSquareClick(isFill: !model.fillOnTop, model: model) }
                } else {
                    super.keyDown(with: event)
                }
            case "X":
                // Shift+X, no Cmd: the action `workspace/shortcuts.yaml` names (row 786).
                if !hasCmd {
                    if let model = controller?.model { LayersPanel.dispatchYamlAction("swap_fill_stroke", model: model) }
                } else {
                    super.keyDown(with: event)
                }
            default:
                // View shortcuts (Cmd+0/Alt+0/1, Cmd+=, Cmd+-).
                // Per ZOOM_TOOL.md §Keyboard shortcuts and actions.
                if hasCmd {
                    switch chars {
                    case "0":
                        let hasAlt = event.modifierFlags.contains(.option)
                        runViewAction(hasAlt ? "fit_all_artboards"
                                             : "fit_active_artboard")
                        return
                    case "1":
                        runViewAction("zoom_to_actual_size")
                        return
                    case "=", "+":
                        runViewAction("zoom_in")
                        return
                    case "-", "_":
                        runViewAction("zoom_out")
                        return
                    default:
                        break
                    }
                }
                // Spacebar pass-through to Hand. Save the current tool
                // to priorToolForSpacebar and switch to Hand. Per
                // HAND_TOOL.md §Spacebar pass-through. The matching
                // keyup is in keyUp(with:). Handled here (ahead of the
                // bundle resolver) so Space keeps its modal precedence;
                // " " has no shortcuts.yaml entry anyway.
                if chars == " " {
                    if currentTool != .hand && priorToolForSpacebar == nil {
                        priorToolForSpacebar = currentTool
                        // Route through the store path so the Hand slot
                        // highlights / its glyph shows while Space is held,
                        // matching a keyboard / flyout selection.
                        selectToolByYamlId("hand", fallback: .hand)
                    }
                    return
                }
                // Tool selection is driven by the shared bundle
                // `shortcuts` table (TESTING_STRATEGY.md §5 rec 3,
                // Phase 2b): the per-key tool switch was deleted and
                // replaced by this single fallback. Normalize the
                // event into a KeyChord (single ASCII letter uppercased
                // by KeyChord.init; shift carried separately; Cmd/Ctrl
                // EXCLUDED because those are framework-native menu
                // accelerators handled by NSMenuItem.keyboardShortcut)
                // and resolve it via the same `resolveKeyChord` the
                // cross-language corpus uses. Only `select_tool`
                // results are acted on — menu / fill verbs are handled
                // by the dedicated arms above — and the resolved tool
                // id is dispatched through `onToolChange`, the SAME
                // sink the toolbar's select_tool drives (it sets
                // `currentTool`, whose .onChange mirrors `active_tool`
                // into the store). `charactersIgnoringModifiers`
                // yields the shift-folded glyph (e.g. "B" for Shift+B,
                // "O" for Shift+O), which KeyChord.init uppercases so
                // the shift flag, not case, distinguishes the chord.
                if !hasCmd && !event.modifierFlags.contains(.control) {
                    let chord = KeyChord(
                        key: chars,
                        ctrl: false,
                        shift: hasShift,
                        alt: event.modifierFlags.contains(.option),
                        meta: false
                    )
                    if let resolved = resolveKeyChord(chord),
                       resolved.action == "select_tool",
                       let toolStr = resolved.params["tool"]?.string,
                       let tool = toolFromYamlString(toolStr) {
                        // Drive tool selection through the shared store, the
                        // SAME path the tool-alternates flyout uses: write
                        // active_tool and bump panelStateVersion so the
                        // toolbar body re-renders. Its `.onChange(of: the
                        // store's active_tool)` then syncs ContentView's
                        // `currentTool` @State (in the toolbar's live reactive
                        // scope), which both re-highlights the grid / active-
                        // alternate icon AND activates the tool on the canvas
                        // via updateNSView. We deliberately do NOT use the
                        // canvas's own `onToolChange` @Binding here: written
                        // from this AppKit handler it switches the canvas tool
                        // but does not reliably re-render the sibling toolbar.
                        // Fall back to onToolChange only when no document model
                        // is present (no store to observe).
                        // Space has lent the Hand: a tool's key does nothing until it is
                        // let go (HAND_TOOL.md, "Edge cases").
                        // A key held down says itself again.
                        if priorToolForSpacebar == nil, !event.isARepeat {
                            // A key whose going up was not heard is up.
                            giveBackKeyTool()
                            keyLoan = KeyLoan(keyCode: event.keyCode, prior: currentTool, takes: tool)
                            selectToolByYamlId(toolStr, fallback: tool)
                        }
                        return
                    }
                }
                super.keyDown(with: event)
            }
        }
    }

    /// Apply the named View action from a keyboard chord, through the ONE seam
    /// the View menu and the toolbar double-click also use (``ViewActions``),
    /// which dispatches the YAML action. This method used to re-implement the
    /// verbs here: it read `preferences.viewport.*` correctly but still fitted
    /// `document.artboards.first` where the workspace says
    /// `active_document.current_artboard`, still wrote `zoom_level` alone for
    /// Cmd+1, and had no `fit_in_window` arm at all. RULED 2026-07-27,
    /// transcripts/ZOOM_TOOL.md.
    private func runViewAction(_ name: String) {
        guard let model = controller?.model else { return }
        ViewActions.dispatch(name, model: model)
        needsDisplay = true
    }

    /// Switch the active tool from a keyboard-initiated change (shortcut,
    /// Space→Hand pass-through) so BOTH the live canvas tool and the bundle
    /// toolbar follow. Routes through the model's RELIABLE @Published
    /// `requestTool` channel: the toolbar view's `.onChange(of:
    /// model.toolRequest)` sets ContentView's currentTool @State (which
    /// drives the canvas via updateNSView AND the grid glyph/highlight via
    /// buildToolbarContext). A @Published mutation always re-renders the
    /// @ObservedObject toolbar and re-checks the .onChange — unlike an
    /// AppKit @Binding write from this canvas responder (which does not
    /// reliably re-render the sibling toolbar) or a bare store write (whose
    /// get/panelStateVersion re-check proved flaky for the Space path).
    /// Falls back to the canvas @Binding onToolChange only when no document
    /// model is present.
    private func selectToolByYamlId(_ toolStr: String, fallback: Tool) {
        if let model = controller?.model {
            model.requestTool(toolStr)
        } else {
            onToolChange?(fallback)
        }
    }

    /// The tool that Space lent the Hand for comes back (HAND_TOOL.md §Spacebar
    /// pass-through): Space was let go, or the canvas lost the keys and will not hear it
    /// let go. False when Space lent nothing. Twin of Rust `AppState::give_back_space_tool`.
    @discardableResult
    private func giveBackSpaceTool() -> Bool {
        guard let prior = priorToolForSpacebar else { return false }
        priorToolForSpacebar = nil
        // Restore via the store path so the toolbar slot returns to the
        // prior tool (glyph + highlight), not just the canvas.
        selectToolByYamlId(yamlToolString(prior), fallback: prior)
        return true
    }

    /// The key that took the Zoom tool went up, or the canvas lost the keys
    /// (nil): TOOLS.md, *The key Z lends the Zoom tool*. Twin of Rust
    /// `AppState::give_back_key_tool`.
    private func giveBackKeyTool(_ keyCode: UInt16? = nil) {
        guard let loan = keyLoan, keyCode == nil || loan.keyCode == keyCode else { return }
        keyLoan = nil
        switch loan.ended(active: currentTool, spaceGivesBack: priorToolForSpacebar) {
        case .stay: break
        case .spaceGivesBack(let prior): priorToolForSpacebar = prior
        case .comesBack(let prior): selectToolByYamlId(yamlToolString(prior), fallback: prior)
        }
    }

    /// A step of the view that glides: each paint asks for the next frame.
    private func askForGlideFrame() {
        guard let model = controller?.model else { return }
        model.mayGlide = window?.isVisible == true
            && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        guard model.isGliding, !glideFrameAsked else { return }
        glideFrameAsked = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0 / 60) { [weak self, weak model] in
            self?.glideFrameAsked = false
            guard let model else { return }
            // A canvas that is gone, or shows another document, paints no more frames.
            guard let self, self.window != nil, self.controller?.model === model else { return model.finishGlide() }
            model.stepGlide(now: CACurrentMediaTime() * 1000)
            self.needsDisplay = true
        }
    }

    /// The keys go to another view of the window.
    override func resignFirstResponder() -> Bool {
        guard super.resignFirstResponder() else { return false }
        giveBackKeyTool()
        giveBackSpaceTool()
        return true
    }

    /// The keys go to another window, or to another application.
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        let center = NotificationCenter.default, lost = NSWindow.didResignKeyNotification
        center.removeObserver(self, name: lost, object: nil)
        if let window { center.addObserver(self, selector: #selector(windowLostTheKeys), name: lost, object: window) }
    }
    @objc private func windowLostTheKeys(_: Notification) { giveBackKeyTool(); giveBackSpaceTool() }

    override func keyUp(with event: NSEvent) {
        if event.charactersIgnoringModifiers == " ", giveBackSpaceTool() { return }
        giveBackKeyTool(event.keyCode)
        if let ctx = toolContext, activeTool.onKeyUp(ctx, keyCode: event.keyCode) {
            refreshCursorIfNeeded()
            return
        }
        refreshCursorIfNeeded()
        super.keyUp(with: event)
    }

    override func mouseDown(with event: NSEvent) {
        onFocus?()
        window?.makeFirstResponder(self)
        guard let ctx = toolContext else { return }
        // A press is on the view as it will be, and the key that lent the tool
        // has been used.
        ctx.model.finishGlide()
        keyLoan?.used = true
        let pt = convert(event.locationInWindow, from: nil)
        // The second press of a double-click is a press; the double itself is
        // held until its release (`CanvasClickOrder`, the grammar's order).
        _ = clickOrder.down(clickCount: event.clickCount)
        let shift = event.modifierFlags.contains(.shift)
        let alt = event.modifierFlags.contains(.option)
        // Align panel key-object intercept (Phase 3i, ALIGN.md
        // §Align To target). While the panel is in key-object
        // mode, canvas clicks designate / redesignate / clear the
        // key object instead of going through the active tool.
        // Convert screen → doc coords first; the bounds we hit-test
        // against are in document space. Same math YamlTool's
        // pointerPayload runs.
        let z = ctx.model.zoomLevel
        let docX: Double = z == 0 ? Double(pt.x) : (Double(pt.x) - ctx.model.viewOffsetX) / z
        let docY: Double = z == 0 ? Double(pt.y) : (Double(pt.y) - ctx.model.viewOffsetY) / z
        // The Gradient panel's eyedropper pick (row 198), before the Align
        // intercept and the tool, as the engine and the web order them.
        if gradientStopPickPressIntercept(model: ctx.model, store: ctx.model.stateStore,
                                          docX: docX, docY: docY) {
            ensureBlinkTimer()
            return
        }
        if pickDrawnColor(at: pt, shift: shift, alt: alt) { return }
        if alignKeyObjectPressIntercept(model: ctx.model, store: ctx.model.stateStore,
                                        docX: docX, docY: docY, shift: shift, alt: alt) {
            ensureBlinkTimer()
            return
        }
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
        lastMouseLocationInView = pt
        isPointerDragging = true
        saySnapping(ctx.model, event.modifierFlags)
        activeTool.onPress(ctx, x: pt.x, y: pt.y, shift: shift, alt: alt)
        // A key the press deselected is cleared (ALIGN.md §Panel state).
        syncAlignKeyObjectFromSelection(model: ctx.model, store: ctx.model.stateStore)
        ensureBlinkTimer()
        refreshCursorIfNeeded()
    }

    // MARK: - Navigation gestures (scroll pan / pinch zoom)

    /// Apply an abstract canvas navigation intent through the SAME Model
    /// view-state channel the Hand and Zoom tools use — `doc.pan.apply` writes
    /// `view_offset_x/y`; `doc.zoom.apply` writes `zoom_level` + offsets. No
    /// new mutation channel: this mirrors those exact writes so a gesture and
    /// the equivalent tool drag land the view in the identical place. View
    /// state is per-tab and non-undoable, so — like the tool effects — these
    /// are bare `@Published` field writes, not bracketed ops.
    func applyNavIntent(_ intent: CanvasNavIntent) {
        guard let model = controller?.model else { return }
        model.finishGlide()
        switch intent {
        case let .pan(dx, dy):
            let (ox, oy) = CanvasNavMath.pan(
                offsetX: model.viewOffsetX, offsetY: model.viewOffsetY,
                dx: dx, dy: dy)
            model.viewOffsetX = ox
            model.viewOffsetY = oy
        case let .zoomAbout(factor, ax, ay):
            let minZoom = readPrefNumber("min_zoom", default: 0.1)
            let maxZoom = readPrefNumber("max_zoom", default: 64.0)
            let (z, ox, oy) = CanvasNavMath.zoomAbout(
                zoom: model.zoomLevel,
                offsetX: model.viewOffsetX, offsetY: model.viewOffsetY,
                factor: factor, anchorX: ax, anchorY: ay,
                minZoom: minZoom, maxZoom: maxZoom)
            model.zoomLevel = z
            model.viewOffsetX = ox
            model.viewOffsetY = oy
        case let .zoomPan(factor, ax, ay, pdx, pdy):
            // Composed pinch-while-sliding (SWNAV-008): zoom about the anchor
            // AND apply a concurrent screen-pixel pan in one atomic write, so
            // the two never fight or double-invalidate. Shares the exact clamp
            // + anchor math the SH-2 zoom uses; a zero pan delta is identical to
            // .zoomAbout (SWNAV-004 preserved).
            let minZoom = readPrefNumber("min_zoom", default: 0.1)
            let maxZoom = readPrefNumber("max_zoom", default: 64.0)
            let (z, ox, oy) = CanvasNavMath.zoomAboutWithPan(
                zoom: model.zoomLevel,
                offsetX: model.viewOffsetX, offsetY: model.viewOffsetY,
                factor: factor, anchorX: ax, anchorY: ay,
                panDX: pdx, panDY: pdy,
                minZoom: minZoom, maxZoom: maxZoom)
            model.zoomLevel = z
            model.viewOffsetX = ox
            model.viewOffsetY = oy
        }
        needsDisplay = true
    }

    /// Pointer location at the previous magnify frame, in viewport-local
    /// pixels. `nil` outside a magnify gesture. Used to fold any pointer
    /// translation during a pinch into a concurrent pan (SWNAV-008); reset at
    /// each gesture start so the first frame never pans, cleared at gesture end.
    private var lastMagnifyLocation: NSPoint?

    /// Pinch (magnify) → zoom about the cursor, composing any concurrent
    /// pointer translation as a pan (SH-2 + SWNAV-008). A thin AppKit adapter:
    /// AppKit's `event.magnification` is an incremental fractional delta, so
    /// the multiplicative factor is `1 + magnification`. The anchor is the
    /// cursor position in viewport-local pixels, so the document point under
    /// the fingers stays fixed as the user pinches. If the pointer also moves
    /// between frames, that screen-pixel delta rides along as a pan so
    /// pinch-while-sliding composes in one atomic write (like Figma / native
    /// Preview) instead of resolving to zoom-only. On a stationary trackpad
    /// pinch the pointer does not move, so `panDX/panDY` are 0 and this is
    /// byte-identical to the prior zoom-about-cursor path (SWNAV-004 preserved).
    /// Routes through the shared composed write path, which clamps to the app's
    /// zoom bounds.
    ///
    /// NOTE (SWNAV-008 residual): AppKit reports the *pointer* location here,
    /// not the two-finger centroid — the pointer is stationary during an
    /// in-place trackpad pinch, so this composition only contributes when the
    /// cursor genuinely moves mid-gesture. Interleaving a two-finger *scroll*
    /// with a pinch (the other pan-during-pinch source) depends on whether the
    /// OS delivers `scrollWheel` during a magnify sequence — hardware/OS
    /// dependent, and left to the manual smoke to characterize.
    override func magnify(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        let factor = 1.0 + Double(event.magnification)
        // Fresh gesture (or a missed prior end): drop the stale tracker so the
        // first frame seeds without panning.
        if event.phase.contains(.began) { lastMagnifyLocation = nil }
        let panDX = lastMagnifyLocation.map { Double(pt.x - $0.x) } ?? 0
        let panDY = lastMagnifyLocation.map { Double(pt.y - $0.y) } ?? 0
        if event.phase.contains(.ended) || event.phase.contains(.cancelled) {
            lastMagnifyLocation = nil
        } else {
            lastMagnifyLocation = pt
        }
        applyNavIntent(.zoomPan(factor: factor,
                                anchorX: Double(pt.x), anchorY: Double(pt.y),
                                panDX: panDX, panDY: panDY))
    }

    // MARK: - Canvas context menu (SH-3)

    /// Right-click / two-finger-tap on the canvas → a thin AppKit edit menu of
    /// EXISTING verbs. Item set, titles, and enabled predicates come from the
    /// data-described ``CanvasContextMenu`` (which mirrors the menubar.yaml Edit
    /// predicates); each item dispatches through the SAME path the main menu /
    /// keyboard use — cut/copy/paste share ``EditClipboard`` with the Edit menu,
    /// Delete mirrors the canvas keyboard Delete, Select All runs its YAML as
    /// the menu does. No new verbs, no new dispatch channel.
    override func menu(for event: NSEvent) -> NSMenu? {
        guard let model = controller?.model else { return nil }
        let hasSelection = !model.document.selection.isEmpty
        let hasTab = true  // a canvas with a model is an open tab (tab_count > 0)
        let selectors: [CanvasContextMenu.Item: Selector] = [
            .cut:       #selector(contextCut(_:)),
            .copy:      #selector(contextCopy(_:)),
            .paste:     #selector(contextPaste(_:)),
            .delete:    #selector(contextDelete(_:)),
            .selectAll: #selector(contextSelectAll(_:)),
        ]
        return CanvasNSView.buildContextMenu(
            hasSelection: hasSelection, hasTab: hasTab,
            target: self, selectors: selectors)
    }

    /// Stable identifier stamped on EVERY item this view builds for its canvas
    /// context menu (verbs and separators alike). Lets `willOpenMenu` — which
    /// runs after AppKit has appended its automatic extras — tell OUR items
    /// apart from the macOS-injected ones WITHOUT matching localized titles.
    static let contextMenuItemIdentifier =
        NSUserInterfaceItemIdentifier("jas.canvas.contextMenu.item")

    /// Build the canvas context menu from the `CanvasContextMenu` data model.
    /// Extracted from `menu(for:)` so the item set / order / titles / enabled
    /// predicates AND the system-suppression flags are unit-testable without a
    /// live NSEvent. Every action is an EXISTING verb; no new dispatch channel.
    ///
    /// System-injected extras are suppressed via the SUPPORTED, title-independent
    /// opt-outs: `allowsContextMenuPlugIns = false` (no third-party contextual
    /// plug-ins) and, on macOS 15.2+, `automaticallyInsertsWritingToolsItems =
    /// false` (no auto Writing Tools rows). Anything the OS still appends at
    /// display time (AutoFill / Start Dictation / Emoji & Symbols) is swept in
    /// `willOpenMenu` by identifier — see `stripInjectedContextMenuItems`.
    static func buildContextMenu(
        hasSelection: Bool, hasTab: Bool,
        target: AnyObject?, selectors: [CanvasContextMenu.Item: Selector]
    ) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false  // enabled state is set explicitly below
        menu.allowsContextMenuPlugIns = false
        if #available(macOS 15.2, *) {
            menu.automaticallyInsertsWritingToolsItems = false
        }
        for item in CanvasContextMenu.Item.allCases {
            if CanvasContextMenu.separatorBefore(item) {
                let sep = NSMenuItem.separator()
                sep.identifier = contextMenuItemIdentifier
                menu.addItem(sep)
            }
            let mi = NSMenuItem(title: CanvasContextMenu.title(item),
                                action: selectors[item], keyEquivalent: "")
            mi.target = target
            mi.identifier = contextMenuItemIdentifier
            mi.isEnabled = CanvasContextMenu.isEnabled(
                item, hasSelection: hasSelection, hasTab: hasTab)
            menu.addItem(mi)
        }
        return menu
    }

    /// Remove any item NOT stamped with `contextMenuItemIdentifier` — i.e. the
    /// macOS-injected extras (Writing Tools / AutoFill / Start Dictation / Emoji
    /// & Symbols) AppKit appends to a first-responder view's context menu. The
    /// spec is exactly the five house verbs + their two dividers, so "keep ours,
    /// drop everything else" is both correct and future-proof against new OS
    /// additions. Title-independent by construction. Kept as a pure static so
    /// the rule is unit-testable without presenting a live menu.
    static func stripInjectedContextMenuItems(from menu: NSMenu) {
        // menu.items returns a snapshot copy, so removing from the live menu
        // while iterating it is safe.
        for item in menu.items where item.identifier != contextMenuItemIdentifier {
            menu.removeItem(item)
        }
    }

    /// Belt-and-suspenders to the declarative opt-outs in `buildContextMenu`:
    /// `willOpenMenu` runs after AppKit has populated any automatic items, so it
    /// is the sanctioned point to strip whatever the OS still appended. Scoped to
    /// THIS view's context menu — the SwiftUI menu-BAR Edit menu is a separate
    /// NSMenu that never routes through here, so it is unaffected.
    override func willOpenMenu(_ menu: NSMenu, with event: NSEvent) {
        CanvasNSView.stripInjectedContextMenuItems(from: menu)
        super.willOpenMenu(menu, with: event)
    }

    // While text is being typed each of these is the session's, as its key is
    // (row 532; TYPE_TOOL.md, Edit commands while typing).
    @objc private func contextCut(_ sender: Any?) {
        guard let model = controller?.model, !MenuActions.runInTextSession("cut", model: model) else { return }
        EditClipboard.cutSelection(model, pasteboard: pasteboard, confirmOrphaning: JasCommands.confirmOrphaningCut)
    }

    @objc private func contextCopy(_ sender: Any?) {
        guard let model = controller?.model, !MenuActions.runInTextSession("copy", model: model) else { return }
        EditClipboard.copy(model: model, pasteboard: pasteboard)
    }

    @objc private func contextPaste(_ sender: Any?) {
        guard let model = controller?.model, !MenuActions.runInTextSession("paste", model: model) else { return }
        EditClipboard.paste(action: "paste", model: model, pasteboard: pasteboard, onDialogOpened: onOpenDialog)
    }

    @objc private func contextDelete(_ sender: Any?) {
        // Delete's key is no command chord, so it is sent as itself.
        if controller?.model.currentEditSession?.sendKey?("Delete", KeyMods()) == true { return }
        performDeleteSelection()
    }

    @objc private func contextSelectAll(_ sender: Any?) {
        guard let model = controller?.model, !MenuActions.runInTextSession("select_all", model: model) else { return }
        LayersPanel.dispatchYamlAction("select_all", model: model)
    }

    /// Delete the current selection with the reference-aware warn-then-orphan
    /// guard — the canvas's single Delete path, shared by the keyboard Delete /
    /// Backspace and the context-menu Delete so they behave identically.
    private func performDeleteSelection() {
        guard let model = controller?.model else { return }
        JasCommands.runDeleteSelection(model)
    }

    /// Two-finger scroll → pan (SH-1). A thin AppKit adapter: read the event's
    /// scrolling deltas, translate to an abstract pan intent, and route it
    /// through the shared pan write path. Momentum "just works" — AppKit
    /// delivers momentum frames as further scrollWheel events and we apply
    /// each delta as it arrives.
    override func scrollWheel(with event: NSEvent) {
        let intent = CanvasNavAdapter.panIntent(
            scrollingDeltaX: Double(event.scrollingDeltaX),
            scrollingDeltaY: Double(event.scrollingDeltaY),
            hasPreciseScrollingDeltas: event.hasPreciseScrollingDeltas)
        applyNavIntent(intent)
    }

    /// How things catch at this moment (specification/SNAPPING.md): not while
    /// Cmd is held.
    private func howItCatches(_ model: Model, _ keys: NSEvent.ModifierFlags) -> Snapping? {
        Snapping.now(free: keys.contains(.command), painted: AlignInput.fromPanelState(model.stateStore).usePreviewBounds)
    }

    /// Said before each event of the pointer that the tool gets.
    private func saySnapping(_ model: Model, _ keys: NSEvent.ModifierFlags) {
        model.snapping = howItCatches(model, keys)
    }

    override func flagsChanged(with event: NSEvent) {
        super.flagsChanged(with: event)
        // A tool that asks for it (`follows_modifiers`) gets its last move again
        // with the new keys, also in the middle of a drag, so that a line snaps
        // to its step when Shift goes down.
        if let ctx = toolContext,
           let again = activeTool.moveToRepeat(shift: event.modifierFlags.contains(.shift),
                                               alt: event.modifierFlags.contains(.option),
                                               snapping: howItCatches(ctx.model, event.modifierFlags)) {
            activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
            saySnapping(ctx.model, event.modifierFlags)
            activeTool.onMove(ctx, x: again.x, y: again.y,
                              shift: event.modifierFlags.contains(.shift),
                              alt: event.modifierFlags.contains(.option), dragging: again.dragging)
            refreshCursorIfNeeded()
            return
        }
        guard let ctx = toolContext, !isPointerDragging,
              let pt = lastMouseLocationInView, bounds.contains(pt) else {
            refreshCursorIfNeeded()
            return
        }
        let shift = event.modifierFlags.contains(.shift)
        let alt = event.modifierFlags.contains(.option)
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
        saySnapping(ctx.model, event.modifierFlags)
        activeTool.onMove(ctx, x: pt.x, y: pt.y, shift: shift, alt: alt, dragging: false)
        refreshCursorIfNeeded()
    }

    override func mouseMoved(with event: NSEvent) {
        guard let ctx = toolContext else { return }
        let pt = convert(event.locationInWindow, from: nil)
        lastMouseLocationInView = pt
        // Shift counts without the button too: the Pen's next line follows it.
        let shift = event.modifierFlags.contains(.shift)
        let alt = event.modifierFlags.contains(.option)
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
        saySnapping(ctx.model, event.modifierFlags)
        activeTool.onMove(ctx, x: pt.x, y: pt.y, shift: shift, alt: alt, dragging: false)
        if activeTool.isEditing() {
            window?.invalidateCursorRects(for: self)
        } else {
            refreshCursorIfNeeded()
        }
    }

    override func mouseDragged(with event: NSEvent) {
        guard let ctx = toolContext else { return }
        let pt = convert(event.locationInWindow, from: nil)
        lastMouseLocationInView = pt
        let shift = event.modifierFlags.contains(.shift)
        // PATH B: read the LIVE Option modifier here, mirroring how mouseDown /
        // mouseUp already read it for onPress / onRelease. This is the seam that
        // lets the Selection tool's mid-drag alt-copy branch (selection.yaml) fire
        // when the user presses Option AFTER the drag begins.
        let alt = event.modifierFlags.contains(.option)
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
        saySnapping(ctx.model, event.modifierFlags)
        activeTool.onMove(ctx, x: pt.x, y: pt.y, shift: shift, alt: alt, dragging: true)
        refreshCursorIfNeeded()
    }

    override func mouseUp(with event: NSEvent) {
        isPointerDragging = false
        guard let ctx = toolContext else { return }
        let pt = convert(event.locationInWindow, from: nil)
        lastMouseLocationInView = pt
        let shift = event.modifierFlags.contains(.shift)
        let alt = event.modifierFlags.contains(.option)
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
        saySnapping(ctx.model, event.modifierFlags)
        activeTool.onRelease(ctx, x: pt.x, y: pt.y, shift: shift, alt: alt)
        syncAlignKeyObjectFromSelection(model: ctx.model, store: ctx.model.stateStore)
        // The held double-click, after its release (`CanvasClickOrder`).
        if clickOrder.up().contains(.doubleClick) {
            activeTool.onDoubleClick(ctx, x: pt.x, y: pt.y)
            ensureBlinkTimer()
        }
        // A dialog the tool opened (Scale's Alt-click) moves to the model's
        // store, where the app's dialog view reads it (flask STATUS §285).
        handOffToolEvent(activeTool, model: ctx.model)
        refreshCursorIfNeeded()
    }

    // MARK: - Test helper

    /// Test helper: simulate a complete drag from start to end point.
    func simulateDrag(from start: NSPoint, to end: NSPoint, extend: Bool = false) {
        guard let ctx = toolContext else { return }
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
        activeTool.onPress(ctx, x: start.x, y: start.y, shift: extend, alt: false)
        activeTool.onMove(ctx, x: end.x, y: end.y, shift: extend, alt: false, dragging: true)
        activeTool.onRelease(ctx, x: end.x, y: end.y, shift: extend, alt: false)
    }
}

/// Row 528: macOS shell cursor kinds mapped from the canonical cursor
/// vocabulary in `test_fixtures/cursor_states/cursor_states.json`.
public enum CanvasCursorKind: String, Equatable, CaseIterable {
    case arrow = "arrow"
    case hollowArrow = "hollow_arrow"
    case hollowArrowPlus = "hollow_arrow_plus"
    case crosshair = "crosshair"
    case eyedropper = "eyedropper"
    case openHand = "open_hand"
    case closedHand = "closed_hand"
    case zoomIn = "zoom_in"
    case zoomOut = "zoom_out"
    case move = "move"
    case copy = "copy"
    case nwseResize = "nwse_resize"
    case neswResize = "nesw_resize"
    case nsResize = "ns_resize"
    case ewResize = "ew_resize"
    case rotate = "rotate"
    case ibeam = "ibeam"
    case hidden = "hidden"
}

/// Pure canonical-token -> `CanvasCursorKind` table for the Mac shell, pinned
/// against `test_fixtures/cursor_states/cursor_states.json`.
public enum CanvasCursor {
    public static func kind(for canonical: String) -> CanvasCursorKind? {
        switch canonical {
        case "arrow", "default":       return .arrow
        case "hollow_arrow":           return .hollowArrow
        case "hollow_arrow_plus":      return .hollowArrowPlus
        case "crosshair":              return .crosshair
        case "eyedropper":             return .eyedropper
        case "open_hand", "grab":      return .openHand
        case "grabbing":               return .closedHand
        case "zoom_in", "zoom-in":     return .zoomIn
        case "zoom_out", "zoom-out":   return .zoomOut
        case "move":                   return .move
        case "copy":                   return .copy
        case "nwse-resize":            return .nwseResize
        case "nesw-resize":            return .neswResize
        case "ns-resize":              return .nsResize
        case "ew-resize":              return .ewResize
        case "rotate":                 return .rotate
        case "text", "ibeam":          return .ibeam
        case "none":                   return .hidden
        default:                       return nil
        }
    }
}

/// The Path or TextPath a press at (x, y) opens (``topElementToOpen(_:_:)``): its
/// curve is close. The Type on a Path tool's only route to an existing element,
/// and the only guard before it replaces it: LOCK IS IMMUTABLE
/// (transcripts/LAYER_STRUCTURE.md §13, §15.1), and a hidden path would be
/// converted unseen. `CanvasNSView` injects this into `ToolContext` as the
/// `hitTestPathCurve` closure; it is a free function so a test binds the
/// production walk, not one of its own. Rust `hit_test_path_curve`.
func hitTestPathCurve(in document: Document, x: Double, y: Double, zoom: Double = 1) -> (ElementPath, Element)? {
    let reach = (Double(hitRadius) + 2) / zoom
    return topElementToOpen(document, x, y) { e, path, _, _ in
        switch e {
        case .path(let v): return distanceToCurve(document, path, v.d, x, y) <= reach
        case .textPath(let v): return distanceToCurve(document, path, v.d, x, y) <= reach
        default: return false
        }
    }
}

/// Bridges the CoreGraphics-based CanvasNSView into SwiftUI.
struct CanvasRepresentable: NSViewRepresentable {
    let document: Document
    let controller: Controller
    @Binding var currentTool: Tool
    var onFocus: (() -> Void)?
    var onOpenDialog: ((String, [String: Any]) -> Void)?

    func makeNSView(context: Context) -> CanvasNSView {
        let view = CanvasNSView()
        // macOS 14+ defaults clipsToBounds to false, so an unclipped canvas
        // paints doc-space content (artboard fill, viewport-straddling
        // elements) OVER sibling views — seen live as the canvas obscuring
        // the dock panels. A canvas never legitimately draws outside itself.
        view.clipsToBounds = true
        view.setAccessibilityIdentifier("jas_canvas")
        view.document = document
        view.controller = controller
        view.currentTool = currentTool
        view.onToolRead = { [self] in self.currentTool }
        view.onToolChange = { [self] tool in self.currentTool = tool }
        view.onFocus = onFocus
        view.onOpenDialog = onOpenDialog
        return view
    }

    func updateNSView(_ nsView: CanvasNSView, context: Context) {
        nsView.document = document
        nsView.controller = controller
        nsView.currentTool = currentTool
        nsView.onToolRead = { [self] in self.currentTool }
        nsView.onToolChange = { [self] tool in self.currentTool = tool }
        nsView.onFocus = onFocus
        nsView.onOpenDialog = onOpenDialog
        // SH-5: repaint only when canvas-relevant state changed. SwiftUI re-runs
        // updateNSView for any observed @Published churn (panel state, recent
        // colors, hover, …); most does not touch the canvas, and unconditionally
        // forcing needsDisplay = true made every such churn a whole-canvas
        // repaint. The signature gate keeps every legitimate trigger (document
        // edits, selection, view transform, tool, isolation, key object) while
        // dropping the redundant paints. Correctness over cleverness: it is a
        // full invalidation when something did change — no partial invalidRect,
        // since a document edit can touch anywhere.
        nsView.repaintIfRenderStateChanged()
    }
}
