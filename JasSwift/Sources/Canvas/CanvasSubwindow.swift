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
// drawing helper signature would be invasive; the canvas is
// single-threaded UI, so a file-local resolver `var`, installed for the
// duration of `draw(_:)`, suffices. This mirrors Rust's render-scoped
// thread-local `CURRENT_REF_INDEX` / `RenderResolver`. The cycle-guard
// `VisitSet` is never held here — it stays a fresh local per top-level
// `evaluateWith`, matching the reference.

private var _currentRefResolver: ElementResolver = NullResolver()

/// Install `resolver` as the current render's reference resolver. The
/// caller restores the prior value after the paint (see `draw(_:)`).
private func setCanvasRefResolver(_ resolver: ElementResolver) {
    _currentRefResolver = resolver
}

// Row 203: the precision live geometry paints at, render-scoped like the
// resolver above. `draw(_:)` installs the store's `boolean_precision`, as the
// web's `render::render` and the engine's frame paint (Rust
// `ffi_pointer::engine_paint_precision`); outside a draw it is the default.
private var _currentPaintPrecision: Double = DEFAULT_PRECISION

/// The store's `boolean_precision`, read as the Boolean ops read it
/// (`booleanOptionsFromStore`), or the default when absent.
func canvasPaintPrecision(store: StateStore) -> Double {
    switch store.get("boolean_precision") {
    case let d as Double: return d
    case let i as Int: return Double(i)
    default: return BooleanOptions().precision
    }
}

/// Run `body` with `precision` installed as the paint precision, restoring
/// the prior value after.
func withCanvasPaintPrecision<T>(_ precision: Double, _ body: () -> T) -> T {
    let prior = _currentPaintPrecision
    _currentPaintPrecision = precision
    defer { _currentPaintPrecision = prior }
    return body()
}

private func lookupBrush(_ slug: String) -> [String: Any]? {
    guard let sep = slug.firstIndex(of: "/") else { return nil }
    let libId = String(slug[..<sep])
    let brushSlug = String(slug[slug.index(after: sep)...])
    guard let lib = canvasBrushLibrariesSnapshot()[libId] as? [String: Any],
          let brushes = lib["brushes"] as? [[String: Any]] else {
        return nil
    }
    return brushes.first { ($0["slug"] as? String) == brushSlug }
}

private func calligraphicFromJson(_ brush: [String: Any]) -> CalligraphicBrush? {
    guard (brush["type"] as? String) == "calligraphic" else { return nil }
    let angle = (brush["angle"] as? Double) ?? 0.0
    let roundness = (brush["roundness"] as? Double) ?? 100.0
    let size = (brush["size"] as? Double) ?? 5.0
    return CalligraphicBrush(angle: angle, roundness: roundness, size: size)
}

/// Render a brushed Path: compute the Calligraphic outline polygon
/// and fill it with the path's stroke colour. Returns true if the
/// brushed render handled the path; false to fall back to the plain
/// stroke pipeline (missing brush, non-Calligraphic type).
private func artNum(_ v: Any?) -> Double? {
    if let d = v as? Double { return d }
    if let i = v as? Int { return Double(i) }
    if let n = v as? NSNumber { return n.doubleValue }
    return nil
}

/// Build an `ArtBrush` from the library JSON (inline polygon artwork
/// `artwork: { width, height, polygons: [[[x, y], ...], ...] }`).
private func artFromJson(_ brush: [String: Any], _ strokeWeight: Double) -> ArtBrush? {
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
                    flipAcross: (brush["flip_across"] as? Bool) ?? false,
                    flipAlong: (brush["flip_along"] as? Bool) ?? false,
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
private func patternFromJson(_ brush: [String: Any], _ strokeWeight: Double) -> PatternBrush? {
    guard (brush["type"] as? String) == "pattern",
          let tiles = brush["tiles"] as? [String: Any],
          let side = tiles["side"] as? [String: Any],
          let (width, height, polys) = artPolygons(side) else { return nil }
    return PatternBrush(tileWidth: width, tileHeight: height, side: polys,
                        scale: artNum(brush["scale"]) ?? 100.0,
                        spacing: artNum(brush["spacing"]) ?? 0.0,
                        flipAcross: (brush["flip_across"] as? Bool) ?? false,
                        flipAlong: (brush["flip_along"] as? Bool) ?? false,
                        strokeWeight: strokeWeight)
}

/// Build a `BristleBrush` from the library JSON.
private func bristleFromJson(_ brush: [String: Any], _ strokeWeight: Double) -> BristleBrush? {
    guard (brush["type"] as? String) == "bristle" else { return nil }
    return BristleBrush(size: artNum(brush["size"]) ?? 3.0,
                        density: artNum(brush["density"]) ?? 50.0,
                        thickness: artNum(brush["thickness"]) ?? 30.0,
                        opacity: artNum(brush["opacity"]) ?? 30.0,
                        strokeWeight: strokeWeight)
}

private func drawBrushedPath(_ ctx: CGContext, _ v: Path) -> Bool {
    guard let slug = v.strokeBrush, let master = lookupBrush(slug) else {
        return false
    }
    // Row 410: the element's per-instance overrides are laid over the master
    // at render time (state.yaml stroke_brush_overrides), by the shared law.
    let brush = effectiveBrush(master: master, overrides: v.strokeBrushOverrides)
    let color = v.stroke.map { cgColor($0.color) }
        ?? CGColor(red: 0, green: 0, blue: 0, alpha: 1)
    let strokeWeight = v.stroke?.width ?? 1.0

    // Calligraphic: one variable-width outline polygon.
    if let cal = calligraphicFromJson(brush) {
        let pts = calligraphicOutline(v.d, cal)
        if pts.count < 3 { return true }
        ctx.setFillColor(color)
        ctx.beginPath()
        ctx.move(to: CGPoint(x: pts[0].0, y: pts[0].1))
        for p in pts.dropFirst() {
            ctx.addLine(to: CGPoint(x: p.0, y: p.1))
        }
        ctx.closePath()
        ctx.fillPath()
        return true
    }

    // Art: one artwork warped along the path; fill each warped polygon.
    if let art = artFromJson(brush, strokeWeight) {
        let polys = artAlongPath(v.d, art)
        if polys.isEmpty { return true }
        ctx.setFillColor(color)
        for poly in polys where poly.count >= 3 {
            ctx.beginPath()
            ctx.move(to: CGPoint(x: poly[0][0], y: poly[0][1]))
            for p in poly.dropFirst() {
                ctx.addLine(to: CGPoint(x: p[0], y: p[1]))
            }
            ctx.closePath()
            ctx.fillPath()
        }
        return true
    }

    // Pattern: side tile repeated along the path; fill each warped tile.
    if let pat = patternFromJson(brush, strokeWeight) {
        let polys = patternAlongPath(v.d, pat)
        if polys.isEmpty { return true }
        ctx.setFillColor(color)
        for poly in polys where poly.count >= 3 {
            ctx.beginPath()
            ctx.move(to: CGPoint(x: poly[0][0], y: poly[0][1]))
            for p in poly.dropFirst() {
                ctx.addLine(to: CGPoint(x: p[0], y: p[1]))
            }
            ctx.closePath()
            ctx.fillPath()
        }
        return true
    }

    // Bristle: stroke N offset bristle lines in the stroke colour with
    // per-bristle alpha (they overlap and build up).
    if let br = bristleFromJson(brush, strokeWeight) {
        let lines = bristleStroke(v.d, br)
        if lines.isEmpty { return true }
        let (r, g, b, _): (Double, Double, Double, Double) =
            v.stroke.map { $0.color.toRgba() } ?? (0, 0, 0, 1)
        ctx.setStrokeColor(CGColor(red: r, green: g, blue: b,
                                   alpha: _knockoutShapeOpaque ? 1 : br.alpha()))
        ctx.setLineWidth(br.lineWidth())
        ctx.setLineCap(.round)
        for line in lines where line.count >= 2 {
            ctx.beginPath()
            ctx.move(to: CGPoint(x: line[0][0], y: line[0][1]))
            for p in line.dropFirst() {
                ctx.addLine(to: CGPoint(x: p[0], y: p[1]))
            }
            ctx.strokePath()
        }
        return true
    }

    return false  // other brush types → plain stroke fallback
}

// MARK: - Element drawing

private func nsColor(_ c: Color) -> NSColor {
    let (r, g, b, a) = c.toRgba()
    return NSColor(red: r, green: g, blue: b, alpha: _knockoutShapeOpaque ? 1 : a)
}

private func cgColor(_ c: Color) -> CGColor {
    let (r, g, b, a) = c.toRgba()
    return CGColor(red: r, green: g, blue: b, alpha: _knockoutShapeOpaque ? 1 : a)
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
// other passes and are never culled). Mirrors the existing per-paint globals
// (`_currentRefResolver`, recompute-cache generation): `draw` is a free-function
// pipeline, so this shared state is cleaner than threading a param through every
// recursive `drawElement` call site. `_cullDirtyDoc == nil` disables culling.
private var _cullDirtyDoc: CGRect? = nil
/// Inverse of the doc→device CTM captured right after `draw` applies the view
/// transform. Used to convert an element's local→device matrix (from `ctx.ctm`,
/// which folds in the backing scale) back into backing-scale-free doc space.
private var _cullDocToDeviceInv: CGAffineTransform = .identity

func setCanvasCull(dirtyDoc: CGRect?, docToDevice: CGAffineTransform) {
    _cullDirtyDoc = dirtyDoc
    _cullDocToDeviceInv = docToDevice.inverted()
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

/// The geometric-mean scale of a 2x3 affine — `sqrt(|det|)` of the linear part
/// (`a*d - b*c`). 1.0 for `nil` or a degenerate (det 0) transform. The
/// per-transform building block of `selectionOutlineScale` and the
/// element-stroke counter-scale. Mirrors the Python `transform_scale_factor`
/// (ref commit 8ac2f4d1).
func transformScaleFactor(_ t: Transform?) -> Double {
    guard let t = t else { return 1.0 }
    let det = abs(t.a * t.d - t.b * t.c)
    return det > 0.0 ? det.squareRoot() : 1.0
}

/// Fold this element's own `transform` scale into the inherited `elementScale`
/// and counter-scale its stroke width by the result, returning a stroke-divided
/// COPY of the element.
///
/// Returns `(element, accumulatedScale)` where `accumulatedScale = elementScale *
/// transformScaleFactor(elem.transform)`. When there is an actual scale
/// (`> 1e-6` and `!= 1.0`) and the element carries a stroke, the returned element
/// is a copy whose `stroke.width` is divided by that scale; otherwise `elem` is
/// returned unchanged. An element's own stroke is drawn UNDER the element
/// transform, so the matrix would thicken it (on top of any `scale_strokes` bake
/// at apply time) — a DOUBLE-scale. Rewriting `stroke.width` at the SOURCE (the
/// element copy) cancels the matrix's stroke scaling so the stroke renders at its
/// nominal, zoom-scaled width, AND makes EVERY reader of `stroke.width` — the pen
/// line width AND the Line / Path arrowhead SETBACK — see the divided width. The
/// accumulated scale is threaded to children so a stroked shape inside a
/// transformed group is counter-scaled by the full ancestor chain. Counter-scale
/// uses the ELEMENT transform chain ONLY (not the view/zoom transform), so the
/// stroke still scales with zoom. Mirrors the Python `_counter_scaled_element`
/// (ref commit 8ac2f4d1) and OCaml's `Element.with_stroke` copy.
func counterScaledElement(_ elem: Element, elementScale: Double) -> (element: Element, scale: Double) {
    let scale = elementScale * transformScaleFactor(elem.transform)
    guard scale > 1e-6 && abs(scale - 1.0) > 1e-9 else { return (elem, scale) }
    var out = elem
    if let stroke = elem.stroke {
        out = withStroke(out, stroke: stroke.withWidth(stroke.width / scale))
    }
    // Counter-scale a rounded rect's corner radii too, so the corner stays a
    // fixed size under a scale (scale_corners defaults OFF). When it was ON the
    // apply baked rx,ry *= factor, so the net rendered radius scales once.
    if case .rect(let r) = out, r.rx != 0 || r.ry != 0 {
        out = .rect(Rect(x: r.x, y: r.y, width: r.width, height: r.height,
                         rx: r.rx / scale, ry: r.ry / scale,
                         fill: r.fill, stroke: r.stroke, opacity: r.opacity,
                         transform: r.transform, locked: r.locked,
                         visibility: r.visibility, blendMode: r.blendMode, mask: r.mask,
                         fillGradient: r.fillGradient, strokeGradient: r.strokeGradient,
                         name: r.name, id: r.id))
    }
    return (out, scale)
}

/// The CoreGraphics spelling of a declared `FillRule`. One helper so the
/// mapping is stated once and every interior-painting call site can be
/// grepped by name.
func cgFillRule(_ rule: FillRule) -> CGPathFillRule {
    rule == .evenodd ? .evenOdd : .winding
}

private func setFill(_ ctx: CGContext, _ fill: Fill?) {
    if let fill = fill {
        ctx.setFillColor(cgColor(fill.color))
    }
}

/// Parse a hex string (#rrggbb) into a CGColor, with optional alpha 0-1.
private func cgColorFromHex(_ hex: String, alpha: Double = 1.0) -> CGColor {
    var s = hex
    if s.hasPrefix("#") { s.removeFirst() }
    guard s.count == 6 else { return CGColor(red: 0, green: 0, blue: 0, alpha: CGFloat(alpha)) }
    let r = Int(s.prefix(2), radix: 16) ?? 0
    let g = Int(s.dropFirst(2).prefix(2), radix: 16) ?? 0
    let b = Int(s.dropFirst(4).prefix(2), radix: 16) ?? 0
    return CGColor(
        red: CGFloat(r) / 255, green: CGFloat(g) / 255,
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
private func makeCGGradient(_ g: Gradient) -> CGGradient? {
    if g.type == .freeform || g.stops.count < 2 { return nil }
    var colors: [CGColor] = []
    var locs: [CGFloat] = []
    for stop in g.stops {
        colors.append(cgColorFromHex(stop.color, alpha: _knockoutShapeOpaque ? 1 : stop.opacity / 100.0))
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
                                         _ fillRule: FillRule) {
    guard let cgGradient = makeCGGradient(g) else { return }
    ctx.saveGState()
    ctx.clip(using: cgFillRule(fillRule))
    switch g.type {
    case .linear:
        let rad = g.angle * (Double.pi / 180)
        let halfDiag = sqrt(bbox.width * bbox.width + bbox.height * bbox.height) / 2
        let cx = bbox.midX, cy = bbox.midY
        let dx = cos(rad) * halfDiag
        let dy = -sin(rad) * halfDiag  // canvas y is down
        ctx.drawLinearGradient(
            cgGradient,
            start: CGPoint(x: cx - dx, y: cy - dy),
            end: CGPoint(x: cx + dx, y: cy + dy),
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
    case .radial:
        let cx = bbox.midX, cy = bbox.midY
        let r = max(bbox.width, bbox.height) / 2 * (g.aspectRatio / 100.0)
        ctx.drawRadialGradient(
            cgGradient,
            startCenter: CGPoint(x: cx, y: cy), startRadius: 0,
            endCenter: CGPoint(x: cx, y: cy), endRadius: r,
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
    case .freeform:
        break
    }
    ctx.restoreGState()
}

/// Apply stroke properties to the context. Returns (opacity, align).
///
/// The element-stroke counter-scale already divided `stroke.width` at the source
/// (the element copy in `drawElementBody` via `counterScaledElement`), so this
/// helper applies the width as-is — the element transform on the context no
/// longer thickens it. See `counterScaledElement`.
private func setStroke(_ ctx: CGContext, _ stroke: Stroke?) -> (Double, StrokeAlign) {
    guard let stroke = stroke else { return (1.0, .center) }
    ctx.setStrokeColor(cgColor(stroke.color))
    let nominalWidth = stroke.align == .center ? stroke.width : stroke.width * 2.0
    ctx.setLineWidth(nominalWidth)
    switch stroke.linecap {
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
    // When dash_align_anchors is on, the renderer expands the dashed
    // stroke into solid sub-paths via DashRenderer and draws each as
    // a solid stroke — so the platform's dash pattern must be empty
    // here. See DASH_ALIGN.md §Algorithm.
    if !stroke.dashPattern.isEmpty && !stroke.dashAlignAnchors {
        ctx.setLineDash(phase: 0, lengths: stroke.dashPattern.map { CGFloat($0) })
    } else {
        ctx.setLineDash(phase: 0, lengths: [])
    }
    return (stroke.opacity, stroke.align)
}

/// Stroke the current path with alignment clipping.
private func strokeAligned(_ ctx: CGContext, _ align: StrokeAlign) {
    switch align {
    case .center:
        ctx.strokePath()
    case .inside:
        ctx.saveGState()
        ctx.clip()
        ctx.strokePath()
        ctx.restoreGState()
    case .outside:
        ctx.saveGState()
        ctx.addRect(CGRect(x: -1e6, y: -1e6, width: 2e6, height: 2e6))
        ctx.clip(using: .evenOdd)
        ctx.strokePath()
        ctx.restoreGState()
    }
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

private func fillAndStroke(_ ctx: CGContext, _ fill: Fill?, _ stroke: Stroke?,
                           fillRule: FillRule = .nonzero) {
    let hasFill = fill != nil
    let hasStroke = stroke != nil
    // The path's DECLARED fill rule decides which points are inside it
    // (transcripts/BOOLEAN.md). Filling a multi-subpath path with the
    // winding rule when it declares even-odd FILLS ITS HOLES - which is
    // exactly the bug every multi-ring boolean result used to hit here.
    let cgRule: CGPathFillRule = cgFillRule(fillRule)
    if hasFill && hasStroke {
        setFill(ctx, fill)
        let (_, align) = setStroke(ctx, stroke)
        if align == .center && fillRule == .nonzero {
            ctx.drawPath(using: .fillStroke)
        } else if align == .center {
            // drawPath has no even-odd fill+stroke mode, so fill with
            // the rule and re-add the path for the stroke.
            let saved = ctx.path
            ctx.fillPath(using: cgRule)
            if let pth = saved { ctx.addPath(pth) }
            strokeAligned(ctx, align)
        } else {
            // Fill first, then stroke with alignment clipping
            ctx.fillPath(using: cgRule)
            // Re-add the path since fillPath consumed it
            // For non-center alignment, caller must handle path re-addition
            // Fallback: just use fillStroke (alignment requires path re-tracing)
            // For shapes that go through fillStrokeOrOutline, this is sufficient
        }
    } else if hasFill {
        setFill(ctx, fill)
        ctx.fillPath(using: cgRule)
    } else if hasStroke {
        let (_, align) = setStroke(ctx, stroke)
        strokeAligned(ctx, align)
    }
}

/// Configure `ctx` for an outline-mode draw of a shape: no fill, a
/// thin black stroke. The spec says "stroke of size 0"; in practice
/// a 0-width stroke renders nothing on CGContext, so we use the
/// minimum visible width (1 point). Used when an element's effective
/// visibility is `.outline`.
private func applyOutlineStyle(_ ctx: CGContext) {
    ctx.setFillColor(CGColor(gray: 0, alpha: 0))
    ctx.setStrokeColor(CGColor(red: 0, green: 0, blue: 0, alpha: 1))
    ctx.setLineWidth(1.0)
    ctx.setLineCap(.butt)
    ctx.setLineJoin(.miter)
}

/// Either fill+stroke as configured, or stroke a thin black outline
/// when `outline == true`. Text and TextPath are not invoked through
/// this helper — they always render in preview style.
private func fillStrokeOrOutline(_ ctx: CGContext, _ fill: Fill?, _ stroke: Stroke?, outline: Bool) {
    fillStrokeOrOutline(ctx, fill, stroke, fillGradient: nil, strokeGradient: nil, bbox: .zero,
                        outline: outline)
}

private func fillStrokeOrOutline(
    _ ctx: CGContext, _ fill: Fill?, _ stroke: Stroke?,
    fillGradient: Gradient?, bbox: CGRect, outline: Bool
) {
    fillStrokeOrOutline(ctx, fill, stroke, fillGradient: fillGradient, strokeGradient: nil, bbox: bbox,
                        outline: outline)
}

/// Phase 6 + 8: gradient-aware fill + stroke. When fillGradient is
/// set, renders the gradient over the current path. When
/// strokeGradient is set, replaces the path with its stroked outline
/// and fills that with the gradient (CGContext gradient APIs are
/// fill-oriented).
///
/// Each of THIS function's own interior-painting branches takes
/// `fillRule` — the gradient fill (via the clip), the solid fill under a
/// gradient stroke, and `fillAndStroke`. That is a claim about this
/// function only: the `.path` arm of `drawElementBody` paints interiors in
/// three further places that never reach here (brushed stroke, variable
/// width, anchor-aligned dashes), and those pass `v.fillRule` to
/// `cgFillRule` themselves. Within THIS FILE, grepping `cgFillRule` finds
/// every fill that reads a Path element's declared rule; the remaining bare
/// `fillPath()` calls here paint brush outline polygons, a Rect,
/// live-element rings and selection handles, none of which carry a rule,
/// and jas_dioxus fills each of those with a bare `ctx.fill()` too. Says
/// nothing about other files: PDF export, for one, ignores the rule
/// entirely — symmetrically in both ports.
///
/// Internal (not private) so Tests/Canvas/GradientFillRuleTests.swift can
/// pixel-check the branches here: CGContext state is the only place the
/// winding rule is observable, so there is nothing to assert from outside.
func fillStrokeOrOutline(
    _ ctx: CGContext,
    _ fill: Fill?,
    _ stroke: Stroke?,
    fillGradient: Gradient?,
    strokeGradient: Gradient?,
    bbox: CGRect,
    outline: Bool,
    fillRule: FillRule = .nonzero
) {
    if outline {
        applyOutlineStyle(ctx)
        ctx.strokePath()
        return
    }
    let strokeIsGradient = strokeGradient.flatMap(makeCGGradient) != nil
    if let g = fillGradient, makeCGGradient(g) != nil {
        let savedPath = ctx.path
        fillCurrentPathWithGradient(ctx, g, bbox, fillRule)
        if let stroke = stroke {
            if let p = savedPath { ctx.addPath(p) }
            if strokeIsGradient, let sg = strokeGradient {
                fillStrokedPathWithGradient(ctx, stroke: stroke, gradient: sg, bbox: bbox)
            } else {
                let (_, align) = setStroke(ctx, stroke)
                strokeAligned(ctx, align)
            }
        }
    } else if let stroke = stroke, strokeIsGradient, let sg = strokeGradient {
        // Solid (or no) fill + gradient stroke.
        let savedPath = ctx.path
        if let fill = fill {
            setFill(ctx, fill)
            ctx.fillPath(using: cgFillRule(fillRule))
            if let p = savedPath { ctx.addPath(p) }
        }
        fillStrokedPathWithGradient(ctx, stroke: stroke, gradient: sg, bbox: bbox)
    } else {
        fillAndStroke(ctx, fill, stroke, fillRule: fillRule)
    }
}

/// Phase 8: replace the current path with its stroked outline and
/// fill the outline with a gradient. The stroke width / cap / join
/// generate the outline; the gradient fills it.
private func fillStrokedPathWithGradient(
    _ ctx: CGContext, stroke: Stroke, gradient: Gradient, bbox: CGRect
) {
    ctx.saveGState()
    // `stroke.width` was already divided at the source (the element copy in
    // `drawElementBody`), so use it as-is. See `counterScaledElement`.
    ctx.setLineWidth(CGFloat(stroke.width))
    switch stroke.linecap {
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
    if !stroke.dashPattern.isEmpty {
        ctx.setLineDash(phase: 0, lengths: stroke.dashPattern.map { CGFloat($0) })
    }
    ctx.replacePathWithStrokedPath()
    // The stroked OUTLINE is new geometry, not the element's interior: its
    // regions are all positively wound, so it fills with the winding rule
    // whatever the element declares. Even-odd here would cancel the
    // overlaps a stroke naturally produces (joins, self-crossings).
    fillCurrentPathWithGradient(ctx, gradient, bbox, .nonzero)
    ctx.restoreGState()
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

/// Parse a percent scale string (e.g. "120"). Empty / unparseable = 1.0.
private func parseScalePercent(_ s: String) -> Double {
    let t = s.trimmingCharacters(in: .whitespaces)
    if t.isEmpty { return 1.0 }
    return (Double(t) ?? 100.0) / 100.0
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
private func parseBaselineShift(_ s: String, fontSize: Double) -> (Double, Double) {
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
private func letterSpacingPx(_ letterSpacing: String, _ kerning: String, fontSize: Double) -> Double {
    let ls = parseEm(letterSpacing) ?? 0.0
    let k  = parseEm(kerning) ?? 0.0
    return (ls + k) * fontSize
}

/// Draw a Text element's tspans in sequence on a shared baseline,
/// each using its effective font (override || parent-element
/// fallback) and effective text-decoration. Mirrors Rust's
/// `draw_segmented_text`. Covers TSPAN.md's rendering "minimum
/// subset": different fonts and decorations across tspans on one
/// line. Omits per-tspan baseline-shift / transform / rotate / dx
/// and multi-line wrapping — those still collapse to the element
/// defaults for now.
private func drawSegmentedText(_ ctx: CGContext, _ v: Text) {
    let parentBold = v.fontWeight == "bold"
    let parentItalic = v.fontStyle == "italic" || v.fontStyle == "oblique"
    let parentDecorTokens: [String] = v.textDecoration
        .split(separator: " ")
        .map(String.init)
        .filter { !$0.isEmpty && $0 != "none" }

    let foreground: NSColor
    if let fill = v.fill {
        foreground = nsColor(fill.color)
    } else {
        foreground = .black
    }

    // Line stride: explicit lineHeight ("Npt") wins; otherwise fall
    // back to the element's fontSize (Auto = 100% in segmented mode,
    // matches the flat path's layoutFs default when lineHeight is
    // empty). Newlines inside any tspan content advance lineIdx.
    let lineStride: Double = parsePt(v.lineHeight) ?? v.fontSize
    let firstBaselineY = v.y + v.fontSize * 0.8
    ctx.textMatrix = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: 0)

    var cx = v.x
    var lineIdx = 0
    for t in v.tspans {
        if t.content.isEmpty { continue }
        let effFamily = t.fontFamily ?? v.fontFamily
        let effSize = t.fontSize ?? v.fontSize
        let effBold = t.fontWeight.map { $0 == "bold" } ?? parentBold
        let effItalic = t.fontStyle.map { $0 == "italic" || $0 == "oblique" } ?? parentItalic
        // Effective text-transform / font-variant: tspan override
        // (when set) wins over the element-level value. applyTextTransform
        // upper-cases for "uppercase" and small-caps (placeholder for the
        // latter — same convention Rust / OCaml ship).
        let effTextTransform = t.textTransform ?? v.textTransform
        let effFontVariant = t.fontVariant ?? v.fontVariant
        let displayContent = applyTextTransform(effTextTransform, effFontVariant, t.content)

        let font = resolveFont(family: effFamily, bold: effBold,
                               italic: effItalic, size: effSize)

        // Effective decoration: Some([..]) overrides parent (empty
        // list = explicit no-decoration); nil inherits parent tokens.
        let hasUnderline: Bool
        let hasStrike: Bool
        if let members = t.textDecoration {
            hasUnderline = members.contains("underline")
            hasStrike = members.contains("line-through")
        } else {
            hasUnderline = parentDecorTokens.contains("underline")
            hasStrike = parentDecorTokens.contains("line-through")
        }
        var attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: foreground,
        ]
        if hasUnderline { attrs[.underlineStyle] = NSUnderlineStyle.single.rawValue }
        if hasStrike { attrs[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }

        // Per-tspan positioning:
        //   dx (em): leading-edge horizontal nudge scaled by effSize
        //   baselineShift (pt, + is up): shifts baseline for this tspan
        //     (NSView is flipped, so + up means smaller y).
        //   rotate (deg) / transform (SVG matrix): wrap the tspan draw
        //     around its starting baseline point.
        let dxPx = (t.dx ?? 0.0) * effSize
        cx += dxPx
        let bShift = t.baselineShift ?? 0.0
        let rotDeg = t.rotate ?? 0.0
        let rotRad = rotDeg * (Double.pi / 180)
        let hasRotate = rotRad != 0.0
        let hasTransform = t.transform != nil

        // Split the tspan's content on newlines and draw each segment
        // on its own visual line. A trailing empty segment after a
        // closing newline starts a fresh line (cx reset, lineIdx
        // advanced) so the next tspan begins where the user expects.
        let parts = displayContent.split(separator: "\n", omittingEmptySubsequences: false)
        for (i, part) in parts.enumerated() {
            if i > 0 {
                lineIdx += 1
                cx = v.x
            }
            let partStr = String(part)
            if partStr.isEmpty { continue }
            let baselineY = firstBaselineY + Double(lineIdx) * lineStride - bShift
            let line = NSAttributedString(string: partStr, attributes: attrs)
            let ctLine = CTLineCreateWithAttributedString(line)
            if hasRotate || hasTransform {
                ctx.saveGState()
                ctx.translateBy(x: cx, y: baselineY)
                if let tr = t.transform {
                    ctx.concatenate(CGAffineTransform(a: tr.a, b: tr.b, c: tr.c,
                                                        d: tr.d, tx: tr.e, ty: tr.f))
                }
                if hasRotate {
                    ctx.rotate(by: rotRad)
                }
                ctx.textPosition = .zero
                CTLineDraw(ctLine, ctx)
                ctx.restoreGState()
            } else {
                ctx.textPosition = CGPoint(x: cx, y: baselineY)
                CTLineDraw(ctLine, ctx)
            }
            cx += Double(CTLineGetTypographicBounds(ctLine, nil, nil, nil))
        }
    }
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
/// ⚠️ WHAT THIS IS NOT: ``clipIn``'s law is a LUMINANCE soft mask
/// (`A' = A · (0.299R + 0.587G + 0.114B)/255`, PDF §11), and this carrier
/// composites RAW ALPHA. jas_dioxus promotes to luminance
/// (``promote_bytes_to_luminance``) and falls back to exactly this raw-alpha
/// composite when it cannot. So a non-white opaque mask still diverges from
/// Rust here — measured and reported separately; this repair moves the arm
/// from inert to Rust's own fallback, not yet to Rust's primary path.
private func compositeMaskArtwork(
    _ ctx: CGContext,
    _ mask: Mask,
    op: CGBlendMode,
    ancestorVis: Visibility
) {
    ctx.setBlendMode(op)
    ctx.beginTransparencyLayer(auxiliaryInfo: nil)
    ctx.setBlendMode(.normal)
    ctx.setAlpha(1.0)
    drawElement(ctx, mask.subtreeElement, ancestorVis: ancestorVis)
    ctx.endTransparencyLayer()
}

/// Render an element's opacity mask via a CoreGraphics transparency
/// layer. The element body is drawn on a transparent layer; the
/// mask subtree is then composited on top according to ``plan``.
/// The layer is finally merged back into the parent context with
/// the element's own alpha and blend mode applied once at the
/// composite-back step. OPACITY.md §Rendering.
private func drawElementWithMask(
    _ ctx: CGContext,
    _ elem: Element,
    _ mask: Mask,
    plan: MaskPlan,
    ancestorVis: Visibility,
    elementScale: Double = 1.0,
    ancestorAlpha: Double = 1.0
) {
    ctx.saveGState()
    // ⚖️ THE ANCESTORS' PRODUCT COMPOSITES THE LAYER BACK; THE ELEMENT'S OWN
    // OPACITY IS SPENT ONCE, INSIDE — the Swift spelling of jas_dioxus's
    // `mask_blit_alpha(parent_alpha, own) = parent_alpha`, and A6 §6.2's
    // choice of which factor is ISOLATED.
    //
    // ⛔ THIS LINE READ `setAlpha(elementOpacity(elem))`, WHICH SPENT `own`
    // TWICE — once here at composite-back and again inside the layer, where
    // `drawElementBody` applies it to the body. That is jas_dioxus's D-α
    // defect (repaired there 2026-08-24), alive in JasSwift until 2026-08-31,
    // and it DISCARDED the ancestor product on the same line.
    // ⚠️ transcripts/OPACITY.md asserted the opposite — "the Swift port's
    // masked composite already spends the element's own opacity once … read
    // in CanvasSubwindow.swift, not executed". MEASURED: a 0.5 element under
    // a full white mask rendered at 0.25, with the same element unmasked at
    // 0.5 as the control. Pinned by NestedOpacityTests.
    ctx.setAlpha(CGFloat(ancestorAlpha))
    setElementBlend(ctx, elem.blendMode)
    ctx.beginTransparencyLayer(auxiliaryInfo: nil)
    // Inside the layer start from an identity compositing state so
    // the element body / mask subtree don't double-apply the
    // outer alpha / blend. The body pass therefore runs at
    // `ancestorAlpha: 1.0` — its own opacity, once.
    ctx.setAlpha(1.0)
    ctx.setBlendMode(.normal)
    drawElementBody(ctx, elem, ancestorVis: ancestorVis, elementScale: elementScale,
                    ancestorAlpha: 1.0)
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
        // `α_S ← α_S · M` over the whole layer. OPACITY.md §Rendering.
        compositeMaskArtwork(ctx, mask, op: .destinationIn, ancestorVis: ancestorVis)
    case .clipOut:
        // `α_S ← α_S · (1 − M)` over the whole layer. OPACITY.md §Rendering.
        compositeMaskArtwork(ctx, mask, op: .destinationOut, ancestorVis: ancestorVis)
    case .revealOutsideBbox:
        // `clip: false, invert: false`: keep the element body at
        // full alpha outside the mask subtree's bounding box; the bbox
        // clip is already on the context (set above, BEFORE the mask
        // transform), so only the ``.destinationIn`` composite runs
        // here. OPACITY.md §Rendering.
        if let (_, _, bw, bh) = revealBBox, bw > 0, bh > 0 {
            compositeMaskArtwork(ctx, mask, op: .destinationIn, ancestorVis: ancestorVis)
        }
        // Empty-bbox mask: no clip; element body passes through
        // unmodified (mask has nothing to composite against).
    }
    ctx.restoreGState()
    ctx.endTransparencyLayer()
    ctx.restoreGState()
}

/// `elementScale` is the accumulated scale of the ANCESTOR element-transform
/// chain (1.0 at the top level); it is folded with this element's own transform
/// scale inside the body and used to counter-scale strokes / threaded to
/// children. See `counterScaledElement`.
/// Internal (not private) so Tests/Canvas/PathFillRuleRenderTests.swift can
/// pixel-check the interior-painting branches of the `.path` arm: those fills
/// live inside this function and CGContext state is the only place a winding
/// rule is observable.
func drawElement(_ ctx: CGContext, _ elem: Element, ancestorVis: Visibility = .preview,
                 elementScale: Double = 1.0, ancestorAlpha: Double = 1.0) {
    // Opacity mask: when an element carries an active mask,
    // redirect rendering through the mask composite path. The plan
    // encodes which of the three supported composite strategies to
    // use. ``disabled`` / ``linked: false`` fall through to the
    // plain path for now. OPACITY.md §Rendering.
    // A7: a mask does not reduce shape, so shape mode draws the body alone.
    if !_knockoutShapeOpaque, let mask = elem.mask, let plan = maskPlan(mask) {
        drawElementWithMask(ctx, elem, mask, plan: plan, ancestorVis: ancestorVis,
                            elementScale: elementScale, ancestorAlpha: ancestorAlpha)
        return
    }
    drawElementBody(ctx, elem, ancestorVis: ancestorVis, elementScale: elementScale,
                    ancestorAlpha: ancestorAlpha)
}

private func drawElementBody(_ ctx: CGContext, _ inElem: Element, ancestorVis: Visibility = .preview,
                             elementScale: Double = 1.0, ancestorAlpha: Double = 1.0) {
    let effective = min(ancestorVis, inElem.visibility)
    if effective == .invisible { return }
    let outline = effective == .outline
    // Fold this element's own transform scale into the inherited ancestor
    // scale and rebind `elem` to a COPY whose stroke width is divided by that
    // scale, BEFORE the per-shape draw — so EVERY reader of `stroke.width`
    // (the pen line width AND the Line / Path arrowhead setback) sees the
    // divided width, and the element transform on the context does not thicken
    // it. The accumulated `elemScale` is threaded to group/layer children
    // below. Mirrors the Python `_counter_scaled_element` element-copy.
    let (elem, elemScale) = counterScaledElement(inElem, elementScale: elementScale)
    // SH-4 cull: skip cullable leaf elements whose POST-transform doc extent
    // cannot touch the dirty region. `ctx.ctm` here maps this element's parent
    // space → device; compose the element's own transform, then strip the
    // doc→device (backing-scale-carrying) part to land in doc space, where the
    // dirty rect lives. Conservative margin absorbs stroke / miter / AA bleed.
    if let dirty = _cullDirtyDoc, isCullableLeaf(inElem) {
        let own: CGAffineTransform = inElem.transform.map {
            CGAffineTransform(a: $0.a, b: $0.b, c: $0.c, d: $0.d, tx: $0.e, ty: $0.f)
        } ?? .identity
        let localToDoc = own.concatenating(ctx.ctm).concatenating(_cullDocToDeviceInv)
        let strokeW = inElem.stroke?.width ?? 0
        // A dirty-rect bleed margin in device px; its collision with
        // max_zoom's current value is a coincidence.
        let margin = CGFloat(64.0 + strokeW * 4.0) // not-a-viewport-pref
        if !CanvasCull.mayDraw(bounds: inElem.bounds, localToDoc: localToDoc,
                               dirtyDoc: dirty, margin: margin) {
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
    // `ancestorVis` and `elementScale` are threaded the same way for the same
    // reason. Pinned by NestedOpacityTests.
    let baseAlpha = ancestorAlpha * elementOpacity(elem)
    setElementAlpha(ctx, CGFloat(baseAlpha))
    setElementBlend(ctx, elem.blendMode)
    switch elem {
    case .line(let v):
        applyTransform(ctx, v.transform)
        var strokeAlign = StrokeAlign.center
        if outline {
            applyOutlineStyle(ctx)
        } else {
            let (op, al) = setStroke(ctx, v.stroke)
            strokeAlign = al
            setElementAlpha(ctx, CGFloat(baseAlpha * op))
        }
        // Shorten line for arrowheads
        var lx1 = v.x1, ly1 = v.y1, lx2 = v.x2, ly2 = v.y2
        if !outline, let s = v.stroke {
            let dx = lx2 - lx1, dy = ly2 - ly1
            let len = sqrt(dx * dx + dy * dy)
            if len > 0 {
                let ux = dx / len, uy = dy / len
                let startSb = arrowSetback(s.startArrow.name, strokeWidth: s.width, scalePct: s.startArrowScale)
                let endSb = arrowSetback(s.endArrow.name, strokeWidth: s.width, scalePct: s.endArrowScale)
                lx1 += ux * startSb; ly1 += uy * startSb
                lx2 -= ux * endSb; ly2 -= uy * endSb
            }
        }
        if !outline && !v.widthPoints.isEmpty, let s = v.stroke {
            renderVariableWidthLine(ctx, x1: lx1, y1: ly1, x2: lx2, y2: ly2,
                                   widthPoints: v.widthPoints,
                                   strokeColor: cgColor(s.color), linecap: s.linecap)
        } else {
            ctx.move(to: CGPoint(x: lx1, y: ly1))
            ctx.addLine(to: CGPoint(x: lx2, y: ly2))
            if outline { ctx.strokePath() } else { strokeAligned(ctx, strokeAlign) }
        }
        // Arrowheads
        if !outline, let s = v.stroke {
            let center = s.arrowAlign == .centerAtEnd
            drawArrowheadsLine(ctx, x1: v.x1, y1: v.y1, x2: v.x2, y2: v.y2,
                              startName: s.startArrow.name, endName: s.endArrow.name,
                              startScale: s.startArrowScale, endScale: s.endArrowScale,
                              strokeWidth: s.width, strokeColor: cgColor(s.color),
                              centerAtEnd: center)
        }

    case .rect(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        let rect = CGRect(x: v.x, y: v.y, width: v.width, height: v.height)
        if !outline,
           v.rx == 0, v.ry == 0,
           let s = v.stroke,
           s.dashAlignAnchors,
           !s.dashPattern.isEmpty,
           v.fillGradient == nil,
           v.strokeGradient == nil {
            // Anchor-aligned dashing for non-rounded rect: fill (if
            // any) with the rect path, then expand the stroke into
            // solid sub-paths via DashRenderer and stroke each. setStroke
            // already cleared the platform's dash pattern.
            if let fill = v.fill {
                setFill(ctx, fill)
                ctx.addRect(rect)
                ctx.fillPath()
            }
            let cmds: [PathCommand] = [
                .moveTo(v.x, v.y),
                .lineTo(v.x + v.width, v.y),
                .lineTo(v.x + v.width, v.y + v.height),
                .lineTo(v.x, v.y + v.height),
                .closePath,
            ]
            let (_, align) = setStroke(ctx, s)
            let expanded = DashRenderer.expandDashedStroke(
                path: cmds, dashArray: s.dashPattern, alignAnchors: true)
            for sub in expanded {
                buildPath(ctx, sub)
                strokeAligned(ctx, align)
            }
        } else {
            if v.rx > 0 || v.ry > 0 {
                let path = CGPath(roundedRect: rect, cornerWidth: v.rx, cornerHeight: v.ry, transform: nil)
                ctx.addPath(path)
            } else {
                ctx.addRect(rect)
            }
            fillStrokeOrOutline(ctx, v.fill, v.stroke, fillGradient: v.fillGradient, strokeGradient: v.strokeGradient, bbox: rect, outline: outline)
        }


    case .ellipse(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        let rect = CGRect(x: v.cx - v.rx, y: v.cy - v.ry, width: v.rx * 2, height: v.ry * 2)
        ctx.addEllipse(in: rect)
        fillStrokeOrOutline(ctx, v.fill, v.stroke, fillGradient: v.fillGradient, strokeGradient: v.strokeGradient, bbox: rect, outline: outline)

    case .polyline(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        guard !v.points.isEmpty else { break }
        ctx.move(to: CGPoint(x: v.points[0].0, y: v.points[0].1))
        for i in 1..<v.points.count {
            ctx.addLine(to: CGPoint(x: v.points[i].0, y: v.points[i].1))
        }
        let pbbox = polyBBox(v.points)
        fillStrokeOrOutline(ctx, v.fill, v.stroke, fillGradient: v.fillGradient, strokeGradient: v.strokeGradient, bbox: pbbox, outline: outline)

    case .polygon(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        guard !v.points.isEmpty else { break }
        ctx.move(to: CGPoint(x: v.points[0].0, y: v.points[0].1))
        for i in 1..<v.points.count {
            ctx.addLine(to: CGPoint(x: v.points[i].0, y: v.points[i].1))
        }
        ctx.closePath()
        let pbbox = polyBBox(v.points)
        fillStrokeOrOutline(ctx, v.fill, v.stroke, fillGradient: v.fillGradient, strokeGradient: v.strokeGradient, bbox: pbbox, outline: outline)

    case .path(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        if outline {
            buildPath(ctx, v.d)
            applyOutlineStyle(ctx)
            ctx.strokePath()
        } else if v.strokeBrush != nil && drawBrushedPath(ctx, v) {
            // Brushed render handled the entire stroke appearance
            // (BRUSHES.md §Stroke styling interaction). Fill the path
            // first if it has a fill, then return — skip native stroke
            // and arrowheads.
            if v.fill != nil {
                setFill(ctx, v.fill)
                buildPath(ctx, v.d)
                ctx.fillPath(using: cgFillRule(v.fillRule))
            }
        } else {
            // Arc-length-trim the path for arrowheads (see ArrowTrim). Mirrors
            // jas_dioxus render.rs: replaces the old anchor-displacement shorten
            // that deformed curved ends and folded them past the head at large
            // setbacks. `strokeForDraw` butts the trimmed cut so round/projecting
            // caps can't poke into the head base (single cap per stroke -> also
            // butts a one-armed path's free end, an accepted simplification). An
            // empty result is heads-only: the draw calls no-op, arrowheads still
            // draw off v.d.
            var strokeCmds = v.d
            var strokeForDraw = v.stroke
            if let s = v.stroke {
                let startSb = arrowSetback(s.startArrow.name, strokeWidth: s.width, scalePct: s.startArrowScale)
                let endSb = arrowSetback(s.endArrow.name, strokeWidth: s.width, scalePct: s.endArrowScale)
                if startSb > 0 || endSb > 0 {
                    strokeCmds = ArrowTrim.trimPath(v.d, startSetback: startSb, endSetback: endSb)
                    strokeForDraw = s.withLinecap(.butt)
                }
            }
            if !v.widthPoints.isEmpty, let s = strokeForDraw {
                // Fill first if present
                if v.fill != nil {
                    setFill(ctx, v.fill)
                    buildPath(ctx, v.d)
                    ctx.fillPath(using: cgFillRule(v.fillRule))
                }
                // Variable-width stroke
                renderVariableWidthPath(ctx, cmds: strokeCmds,
                                       widthPoints: v.widthPoints,
                                       strokeColor: cgColor(s.color), linecap: s.linecap)
            } else if let s = strokeForDraw,
                      s.dashAlignAnchors,
                      !s.dashPattern.isEmpty,
                      v.fillGradient == nil,
                      v.strokeGradient == nil {
                // Anchor-aligned dashing: fill (if any) with the original
                // path, then expand into solid sub-paths via DashRenderer
                // and stroke each. setStroke already cleared the platform's
                // dash array. Falls back to fillStrokeOrOutline when
                // gradients are involved (gradient stroke goes through
                // replacePathWithStrokedPath which doesn't support our
                // sub-path expansion yet).
                if v.fill != nil {
                    setFill(ctx, v.fill)
                    buildPath(ctx, v.d)
                    ctx.fillPath(using: cgFillRule(v.fillRule))
                }
                let (_, align) = setStroke(ctx, s)
                let expanded = DashRenderer.expandDashedStroke(
                    path: strokeCmds, dashArray: s.dashPattern, alignAnchors: true)
                for sub in expanded {
                    buildPath(ctx, sub)
                    strokeAligned(ctx, align)
                }
            } else {
                // Normal fill+stroke (gradient-aware via fillStrokeOrOutline).
                buildPath(ctx, strokeCmds)
                let b = elem.bounds
                let pbbox = CGRect(x: b.x, y: b.y, width: b.width, height: b.height)
                fillStrokeOrOutline(
                    ctx, v.fill, strokeForDraw,
                    fillGradient: v.fillGradient, strokeGradient: v.strokeGradient,
                    bbox: pbbox, outline: false, fillRule: v.fillRule
                )
            }
            // Arrowheads — anchored at the ORIGINAL v.d endpoints, never the
            // trimmed strokeCmds. The ANGLE is the trim-chord over each head's
            // footprint (see Arrowheads orientation contract).
            if let s = v.stroke {
                let center = s.arrowAlign == .centerAtEnd
                let startSb = arrowSetback(s.startArrow.name, strokeWidth: s.width, scalePct: s.startArrowScale)
                let endSb = arrowSetback(s.endArrow.name, strokeWidth: s.width, scalePct: s.endArrowScale)
                drawArrowheads(ctx, cmds: v.d,
                              startName: s.startArrow.name, endName: s.endArrow.name,
                              startScale: s.startArrowScale, endScale: s.endArrowScale,
                              strokeWidth: s.width, strokeColor: cgColor(s.color),
                              centerAtEnd: center,
                              startSetback: startSb, endSetback: endSb)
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
        // branch to `drawSegmentedText` ignored maxWidth and emitted a
        // single horizontal run, which dropped wrapping inside an area
        // text box once any range carried an override.
        // Baseline-shift: super/sub shrink the font to 70% and
        // offset the baseline; numeric "Npt" shifts up by N pt
        // without resizing. Empty = identity. Mirrors Rust / Python
        // / OCaml canvas.
        let (sizeScale, yShift) = parseBaselineShift(v.baselineShift, fontSize: v.fontSize)
        let effectiveFs = v.fontSize * sizeScale
        let font = resolveFont(family: v.fontFamily,
                               bold: v.fontWeight == "bold",
                               italic: v.fontStyle == "italic" || v.fontStyle == "oblique",
                               size: effectiveFs)
        let color: NSColor
        if let fill = v.fill {
            color = nsColor(fill.color)
        } else {
            color = .black
        }
        var attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: color,
        ]
        // text_decoration: whitespace-split so "line-through underline"
        // toggles both flags (the exact-string checks only matched
        // single values before).
        let tdTokens = v.textDecoration.split(separator: " ").map(String.init)
        if tdTokens.contains("underline") {
            attrs[.underlineStyle] = NSUnderlineStyle.single.rawValue
        }
        if tdTokens.contains("line-through") {
            attrs[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
        }
        // letter_spacing (+ numeric kerning): CoreText takes absolute
        // px via NSAttributedString.Key.kern. Both fields are ``Nem``;
        // accumulate into a single advance (matches Rust / Python).
        let kernPx = letterSpacingPx(v.letterSpacing, v.kerning, fontSize: effectiveFs)
        if kernPx != 0 {
            attrs[.kern] = kernPx as NSNumber
        }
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
        let measure = makeMeasurer(family: v.fontFamily, weight: v.fontWeight,
                                   style: v.fontStyle, size: effectiveFs)
        let maxW = v.isAreaText ? v.width : 0.0
        // text_transform / font_variant: uppercase or lowercase the
        // content before CTLine layout. Small-caps renders as
        // uppercase for now (same placeholder as Rust / OCaml canvas).
        let drawContent = applyTextTransform(v.textTransform, v.fontVariant, v.content)
        // line_height overrides the per-line stride in text_layout when
        // non-empty; empty = Auto = fontSize.
        //
        // Phase 8: when line_height is empty (Character Auto) and the
        // first paragraph wrapper carries jas:auto-leading, override
        // the Auto default with `auto_leading%` of the font size.
        // V1 applies one Auto override element-wide using the first
        // wrapper's value (per-paragraph leading would need
        // layoutText to take per-segment fontSize).
        let layoutFs: Double = {
            if let lh = parsePt(v.lineHeight) { return lh }
            let auto = v.tspans.first(where: { $0.jasRole == "paragraph" })?
                .jasAutoLeading
            if let pct = auto { return effectiveFs * pct / 100.0 }
            return effectiveFs
        }()
        // Phase 5: build paragraph segments from the wrapper tspans
        // (jas_role == "paragraph"). Each wrapper carries its
        // [left/right/first-line] indent and [space-before/after]
        // attributes plus alignment. Empty list → falls through to
        // a single default segment, equivalent to plain layoutText.
        let pSegs = buildParagraphSegments(
            tspans: v.tspans, content: drawContent, isArea: v.isAreaText)
        // Per-character widths from per-tspan effective fonts so the
        // layout matches what the renderer below actually draws — the
        // selection-highlight rectangles in TypeTool index into this
        // same layout, so layout-vs-render width drift would surface
        // as misaligned highlights inside an edit session.
        let perCharW = textPerCharWidths(v.tspans, element: v, sizeScale: sizeScale, spacing: kernPx)
        let lay = layoutTextWithParagraphs(
            drawContent, maxWidth: maxW, fontSize: layoutFs,
            paragraphs: pSegs, measure: measure,
            perCharWidths: perCharW)
        let chars = Array(drawContent)
        let parentBoldFlag = v.fontWeight == "bold"
        let parentItalicFlag = v.fontStyle == "italic" || v.fontStyle == "oblique"
        for line in lay.lines {
            let segChars = chars[line.start..<line.end]
            let segStr = String(segChars)
            let baselineY = v.y + line.baselineY + yShift
            // Per-line x shift comes from the first glyph's x, which
            // the paragraph-aware layout already shifted by
            // leftIndent + firstLineIndent + alignment.
            let lineXShift: Double = (line.glyphStart < lay.glyphs.count)
                ? lay.glyphs[line.glyphStart].x : 0.0
            let layoutLineX = v.x + lineXShift
            // Build the per-line attributed string. Single-tspan with
            // no overrides → reuse element-level `attrs`. Multi-tspan or
            // any override → walk tspans and weave per-segment font /
            // decoration / baseline-offset into a mutable string; the
            // element-level layout already chose the line's char range
            // so wrapping is preserved across formatting changes.
            let lineStr: NSAttributedString = {
                // `renderIsFlat` allows any number of empty paragraph
                // wrappers + body tspans without character overrides
                // through the fast path. Without that the moment the
                // Paragraph panel inserts an empty wrapper before flat
                // content, the slow path would single-line-render the
                // body and the paragraph would collapse.
                let isFlat = v.renderIsFlat
                if isFlat {
                    return NSAttributedString(string: segStr, attributes: attrs)
                }
                let mutable = NSMutableAttributedString()
                var charPos = 0
                for t in v.tspans {
                    let len = t.content.unicodeScalars.count
                    let tStart = charPos
                    let tEnd = charPos + len
                    charPos = tEnd
                    let overlapStart = max(line.start, tStart)
                    let overlapEnd = min(line.end, tEnd)
                    if overlapStart >= overlapEnd { continue }
                    let localStart = overlapStart - tStart
                    let localEnd = overlapEnd - tStart
                    let scalars = Array(t.content.unicodeScalars)
                    let raw = String(String.UnicodeScalarView(scalars[localStart..<localEnd]))
                    let effTT = t.textTransform ?? v.textTransform
                    let effFV = t.fontVariant ?? v.fontVariant
                    let portion = applyTextTransform(effTT, effFV, raw)
                    let effFamily = t.fontFamily ?? v.fontFamily
                    let effSize = t.fontSize ?? effectiveFs
                    let effBold = t.fontWeight.map { $0 == "bold" } ?? parentBoldFlag
                    let effItalic = t.fontStyle.map { $0 == "italic" || $0 == "oblique" }
                        ?? parentItalicFlag
                    let tFont = resolveFont(family: effFamily,
                                            bold: effBold, italic: effItalic,
                                            size: effSize)
                    var pAttrs: [NSAttributedString.Key: Any] = [
                        .font: tFont,
                        .foregroundColor: color,
                    ]
                    let underlineOn: Bool
                    let strikeOn: Bool
                    if let members = t.textDecoration {
                        underlineOn = members.contains("underline")
                        strikeOn = members.contains("line-through")
                    } else {
                        underlineOn = tdTokens.contains("underline")
                        strikeOn = tdTokens.contains("line-through")
                    }
                    if underlineOn {
                        pAttrs[.underlineStyle] = NSUnderlineStyle.single.rawValue
                    }
                    if strikeOn {
                        pAttrs[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
                    }
                    if let bs = t.baselineShift, bs != 0 {
                        // + is UP (CHARACTER.md). CoreText's offset is in TEXT
                        // space, which `textMatrix` (d = -1) flips against
                        // this y-down canvas, so the offset is negated; a
                        // positive one drew a raised range LOWERED.
                        pAttrs[.baselineOffset] = -bs as NSNumber
                    }
                    if kernPx != 0 {
                        pAttrs[.kern] = kernPx as NSNumber
                    }
                    mutable.append(NSAttributedString(string: portion, attributes: pAttrs))
                }
                return mutable
            }()
            // Point-text anchor: the line starts `anchorShift(w)` left of
            // where the layout put it, `w` the width of exactly the runs this
            // line draws (a trailing hard break excluded, as the bounds split
            // on it). Always 0 for area text, and 0 under the default anchor,
            // so every other text draws as before. Mirrors Rust's canvas.
            let anchorDx: Double = {
                if v.textAnchor.isEmpty || v.isAreaText { return 0 }
                let drawn = lineStr.string.hasSuffix("\n")
                    ? lineStr.attributedSubstring(from: NSRange(location: 0, length: lineStr.length - 1))
                    : lineStr
                let w = CTLineGetTypographicBounds(CTLineCreateWithAttributedString(drawn), nil, nil, nil)
                return v.anchorShift(Double(w))
            }()
            let lineX = layoutLineX + anchorDx
            // When the layout stretched glue widths (justify), the
            // single CTLine path would render the line with the
            // canvas's *natural* inter-word advance and the result
            // would look left-flush. Detect that by comparing the
            // line's last visible glyph's right against the natural
            // width of the line text — any non-trivial gap means a
            // glue was stretched and we must position words
            // individually using the layout's per-glyph x.
            let lineGlyphs = Array(lay.glyphs[line.glyphStart..<line.glyphEnd])
            let lastVisibleRight = lineGlyphs
                .filter { !$0.isTrailingSpace }
                .map { $0.right }
                .reduce(0.0, max)
            let firstVisibleX = lineGlyphs
                .filter { !$0.isTrailingSpace }
                .map { $0.x }
                .reduce(Double.infinity, min)
            let naturalW = measure(segStr)
            let layoutW = max(0.0, lastVisibleRight - firstVisibleX)
            let gluesStretched = layoutW > naturalW + 0.5
            // STYLED text asks the shared plan's question instead
            // (`text_runs::stretched`): was a glue glyph laid out wider or
            // narrower than its own character's width? `naturalW` above is
            // measured in the ELEMENT's face, so a styled line holding a
            // wider run (a bold word) read as stretched and drew word by
            // word in the element's attributes. ⚠️ A mutant restoring that
            // test SURVIVES the arms (StyledJustifiedRotationRenderTests): the
            // branch below draws a falsely "stretched" styled line at the
            // layout's x in each tspan's attributes, the same pixels. Only glue
            // that justification SHRINKS differs (the `+ 0.5` test sees growth
            // alone), and a 46-54 pt width sweep found no line that shrinks.
            // The plan's test is kept because it is the plan's.
            let styled = !v.renderIsFlat
            let planStretched = styled && lineGlyphs.contains { g in
                g.idx < line.end && !g.isTrailingSpace
                    && g.idx < chars.count && chars[g.idx].isWhitespace
                    && g.idx < perCharW.count
                    && abs((g.right - g.x) - perCharW[g.idx]) > 1e-6
            }
            // A TSPAN's own rotation, or the element's on STYLED text (TSPAN.md
            // "Rotation"): each glyph turns about its own baseline origin and
            // the pen advances un-rotated. Such a line, or a stretched styled
            // line, draws tspan by tspan in each one's own attributes: a
            // stretched line word by word, each word at its first glyph's
            // layout x, else each portion at its first glyph's x; a turned
            // portion one glyph per frame at its own angle (a tspan's rotate,
            // else the element's), at the glyph's layout x, so a turned line
            // keeps its stretch. Mirrors Rust's shared plan (`text_runs::plan`:
            // `word_runs`, then `per_glyph`).
            let rotatedTspan = styled
                && (rotRad != 0.0 || v.tspans.contains { ($0.rotate ?? 0) != 0 })
            // A decoration is drawn in its glyph's frame (TSPAN.md
            // "Decoration beside a shift or a turn"), but CoreText strokes a
            // line's underline at ONE position whatever a run's
            // `.baselineOffset`. So a line holding a shifted, decorated tspan
            // draws portion by portion, each at its own shifted baseline.
            let shiftedDecorated = styled && v.tspans.contains { t in
                (t.baselineShift ?? 0) != 0 && {
                    let d = t.textDecoration ?? tdTokens
                    return d.contains("underline") || d.contains("line-through")
                }()
            }
            if rotatedTspan || planStretched || shiftedDecorated {
                let glyphX = { (idx: Int) -> Double? in
                    lineGlyphs.first(where: { $0.idx == idx }).map { v.x + anchorDx + $0.x }
                }
                var charPos = 0
                var strPos = 0
                for t in v.tspans {
                    let tStart = charPos
                    charPos += t.content.unicodeScalars.count
                    let s = max(line.start, tStart), e = min(line.end, charPos)
                    if s >= e { continue }
                    // This portion's slice of `lineStr`, which appends each
                    // portion's case-transformed text in tspan order.
                    let own = String(String.UnicodeScalarView(
                        Array(t.content.unicodeScalars)[(s - tStart)..<(e - tStart)]))
                    let len = (applyTextTransform(t.textTransform ?? v.textTransform,
                        t.fontVariant ?? v.fontVariant, own) as NSString).length
                    // The portion's own shift moves its baseline (y down), and
                    // the attribute is dropped so CoreText draws the glyphs AND
                    // their decoration there.
                    let mPiece = NSMutableAttributedString(
                        attributedString: lineStr.attributedSubstring(from: NSRange(location: strPos, length: len)))
                    mPiece.removeAttribute(.baselineOffset, range: NSRange(location: 0, length: mPiece.length))
                    let piece: NSAttributedString = mPiece
                    let portionY = baselineY - (t.baselineShift ?? 0)
                    strPos += len
                    let angle = t.rotate.map { $0 * (Double.pi / 180) } ?? rotRad
                    // The portion's characters: (range in `piece`, index in
                    // the content), and the pieces it draws as: its words on
                    // a stretched line (the glue between them not drawn),
                    // else the whole portion.
                    let ns = piece.string as NSString
                    var glyphs: [(r: NSRange, idx: Int)] = []
                    var at = 0
                    while at < ns.length {
                        let r = ns.rangeOfComposedCharacterSequence(at: at)
                        glyphs.append((r, s + glyphs.count))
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
                    for p in pieces {
                        guard let first = p.first, let last = p.last else { continue }
                        if angle == 0 {
                            guard let x = glyphX(first.idx) else { continue }
                            let span = NSRange(location: first.r.location,
                                               length: last.r.location + last.r.length - first.r.location)
                            ctx.textPosition = CGPoint(x: x, y: portionY)
                            CTLineDraw(CTLineCreateWithAttributedString(piece.attributedSubstring(from: span)), ctx)
                            continue
                        }
                        for g in p {
                            guard let x = glyphX(g.idx) else { continue }
                            ctx.saveGState()
                            ctx.translateBy(x: x, y: portionY)
                            ctx.rotate(by: angle)
                            ctx.textPosition = .zero
                            CTLineDraw(CTLineCreateWithAttributedString(piece.attributedSubstring(from: g.r)), ctx)
                            ctx.restoreGState()
                        }
                    }
                }
            } else if styled || (rotRad == 0.0 && !gluesStretched) {
                let ctLine = CTLineCreateWithAttributedString(lineStr)
                ctx.textPosition = CGPoint(x: lineX, y: baselineY)
                CTLineDraw(ctLine, ctx)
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
                        let str = NSAttributedString(string: wordBuf, attributes: attrs)
                        let ctLine = CTLineCreateWithAttributedString(str)
                        ctx.textPosition = CGPoint(x: wordX, y: baselineY)
                        CTLineDraw(ctLine, ctx)
                        inWord = false
                    }
                }
                if inWord {
                    let str = NSAttributedString(string: wordBuf, attributes: attrs)
                    let ctLine = CTLineCreateWithAttributedString(str)
                    ctx.textPosition = CGPoint(x: wordX, y: baselineY)
                    CTLineDraw(ctLine, ctx)
                }
            } else {
                // Per-glyph rotation: draw each char with its own
                // save / translate / rotate / restore. letter_spacing
                // is folded into the manual advance since individual
                // CTLines don't contribute to each other's kern.
                var cx = lineX
                for ch in segChars {
                    let chStr = NSAttributedString(string: String(ch), attributes: attrs)
                    let ctLine = CTLineCreateWithAttributedString(chStr)
                    ctx.saveGState()
                    ctx.translateBy(x: cx, y: baselineY)
                    ctx.rotate(by: rotRad)
                    ctx.textPosition = .zero
                    CTLineDraw(ctLine, ctx)
                    ctx.restoreGState()
                    cx += measure(String(ch)) + kernPx
                }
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
                if styled && lineStr.length > 0 {
                    hAttrs = lineStr.attributes(at: lineStr.length - 1, effectiveRange: nil)
                    var pos = 0
                    for t in v.tspans {
                        pos += t.content.unicodeScalars.count
                        if line.end <= pos {
                            hAngle = t.rotate.map { $0 * (Double.pi / 180) } ?? rotRad
                            break
                        }
                    }
                }
                let str = NSAttributedString(string: "-", attributes: hAttrs)
                let ctLine = CTLineCreateWithAttributedString(str)
                ctx.saveGState()
                ctx.translateBy(x: hyphenX, y: baselineY)
                ctx.rotate(by: hAngle)
                ctx.textPosition = .zero
                CTLineDraw(ctLine, ctx)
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
                let baselineY = v.y + line.baselineY + yShift
                let markerX = v.x + sp.leftIndent
                let str = NSAttributedString(string: marker, attributes: attrs)
                let ctLine = CTLineCreateWithAttributedString(str)
                ctx.textPosition = CGPoint(x: markerX, y: baselineY)
                CTLineDraw(ctLine, ctx)
            }
        }
        ctx.restoreGState()

    case .textPath(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        let font = resolveFont(family: v.fontFamily,
                               bold: v.fontWeight == "bold",
                               italic: v.fontStyle == "italic" || v.fontStyle == "oblique",
                               size: v.fontSize)
        let color: NSColor
        if let fill = v.fill {
            color = nsColor(fill.color)
        } else {
            color = .black
        }
        // Per-character path walk — baseline_shift / rotation / scale
        // would collide with the path-follow geometry, so they're
        // intentionally ignored for textPath (same as Rust / OCaml /
        // Python canvas).
        let tpContent = applyTextTransform(v.textTransform, v.fontVariant, v.content)
        let tpTdTokens = v.textDecoration.split(separator: " ").map(String.init)
        let tpKernPx = letterSpacingPx(v.letterSpacing, v.kerning, fontSize: v.fontSize)
        // Flatten path to polyline
        let cgPath = CGMutablePath()
        buildCGPath(cgPath, v.d)
        var points: [(Double, Double)] = []
        cgPath.applyWithBlock { elementPtr in
            let el = elementPtr.pointee
            switch el.type {
            case .moveToPoint, .addLineToPoint:
                points.append((el.points[0].x, el.points[0].y))
            case .addCurveToPoint:
                // Flatten cubic bezier
                let n = points.isEmpty ? 0 : points.count - 1
                let (sx, sy) = points.isEmpty ? (0.0, 0.0) : points[n]
                let steps = flattenSteps
                for i in 1...steps {
                    let t = Double(i) / Double(steps)
                    let mt = 1.0 - t
                    let px = mt*mt*mt*sx + 3*mt*mt*t*el.points[0].x + 3*mt*t*t*el.points[1].x + t*t*t*el.points[2].x
                    let py = mt*mt*mt*sy + 3*mt*mt*t*el.points[0].y + 3*mt*t*t*el.points[1].y + t*t*t*el.points[2].y
                    points.append((px, py))
                }
            case .addQuadCurveToPoint:
                let n = points.isEmpty ? 0 : points.count - 1
                let (sx, sy) = points.isEmpty ? (0.0, 0.0) : points[n]
                let steps = flattenSteps
                for i in 1...steps {
                    let t = Double(i) / Double(steps)
                    let mt = 1.0 - t
                    let px = mt*mt*sx + 2*mt*t*el.points[0].x + t*t*el.points[1].x
                    let py = mt*mt*sy + 2*mt*t*el.points[0].y + t*t*el.points[1].y
                    points.append((px, py))
                }
            case .closeSubpath:
                break
            @unknown default:
                break
            }
        }
        guard points.count >= 2 else { break }
        // Compute cumulative distances
        var dists = [0.0]
        for i in 1..<points.count {
            let dx = points[i].0 - points[i-1].0
            let dy = points[i].1 - points[i-1].1
            dists.append(dists[i-1] + hypot(dx, dy))
        }
        guard let totalLen = dists.last, totalLen > 0 else { break }
        var attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
        if tpTdTokens.contains("underline") {
            attrs[.underlineStyle] = NSUnderlineStyle.single.rawValue
        }
        if tpTdTokens.contains("line-through") {
            attrs[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
        }
        var offset = v.startOffset * totalLen
        ctx.saveGState()
        ctx.textMatrix = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: 0)
        for ch in tpContent {
            let chStr = NSAttributedString(string: String(ch), attributes: attrs)
            let line = CTLineCreateWithAttributedString(chStr)
            let cw = CTLineGetTypographicBounds(line, nil, nil, nil)
            let mid = offset + cw / 2
            if mid > totalLen { break }
            // Find segment containing mid
            var seg = 1
            while seg < points.count - 1 && dists[seg] < mid { seg += 1 }
            let d0 = dists[seg - 1], d1 = dists[seg]
            let frac = d1 > d0 ? (mid - d0) / (d1 - d0) : 0
            let (ax, ay) = points[seg - 1], (bx, by) = points[seg]
            let px = ax + frac * (bx - ax)
            let py = ay + frac * (by - ay)
            let angle = atan2(by - ay, bx - ax)
            ctx.saveGState()
            ctx.translateBy(x: px, y: py)
            ctx.rotate(by: angle)
            ctx.textPosition = CGPoint(x: -cw / 2, y: v.fontSize / 3)
            CTLineDraw(line, ctx)
            ctx.restoreGState()
            // letter_spacing / kerning both express as Nem; add to the
            // per-char advance between placements.
            offset += cw + tpKernPx
        }
        ctx.restoreGState()

    case .group(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        // Thread the accumulated element scale (including this group's own
        // transform) so a stroked descendant is counter-scaled by the full
        // ancestor chain — and the accumulated ALPHA for the same reason: a
        // child must multiply into the ancestors' product, not replace it.
        for child in v.children {
            drawElement(ctx, child, ancestorVis: effective, elementScale: elemScale,
                        ancestorAlpha: baseAlpha)
        }

    case .layer(let v):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        for child in v.children {
            drawElement(ctx, child, ancestorVis: effective, elementScale: elemScale,
                        ancestorAlpha: baseAlpha)
        }

    // ⭐ THE LIVE TRANSFORM OPERATION (council 2026-10-16, ruling 4). Like a
    // group: the child draws itself, under the wrapper's own transform and
    // alpha. See `drawTransformed`.
    case .live(.transformed(let t)):
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, t.transform)
        drawTransformed(ctx, t, ancestorVis: effective, elementScale: elemScale,
                        ancestorAlpha: baseAlpha)

    case .live(let v):
        // Evaluate the live element, resolving references against the
        // render-scoped resolver. The cycle guard is a fresh local per
        // top-level evaluate. Per variant we also pick the paint: a
        // reference inherits the resolved target's paint when its own is
        // nil (Fork F3). Mirrors the Rust render arm.
        setElementAlpha(ctx, CGFloat(baseAlpha))
        applyTransform(ctx, v.transform)
        var visiting = VisitSet()
        let ps: BoolPolygonSet
        let liveFill: Fill?
        let liveStroke: Stroke?
        switch v {
        case .compoundShape(let cs):
            ps = cs.evaluateWith(precision: _currentPaintPrecision,
                                 resolver: _currentRefResolver, visiting: &visiting)
            liveFill = cs.fill
            liveStroke = cs.stroke
        case .reference(let r):
            ps = r.evaluateWith(precision: _currentPaintPrecision,
                                resolver: _currentRefResolver, visiting: &visiting)
            let target = _currentRefResolver.resolve(r.target)
            liveFill = r.fill ?? target?.fill
            liveStroke = r.stroke ?? target?.stroke
        case .recorded(let rec):
            // A recorded element renders its replayed (derived) geometry,
            // resolved against its inputs (RECORDED_ELEMENTS.md). Mirrors the
            // Rust render arm.
            ps = rec.evaluateWith(precision: _currentPaintPrecision,
                                  resolver: _currentRefResolver, visiting: &visiting)
            liveFill = rec.fill
            liveStroke = rec.stroke
        case .generated(let gen):
            // A generated element renders its concept's evaluated geometry,
            // resolving the concept via the resolver's registry (CONCEPTS.md).
            ps = gen.evaluateWith(precision: _currentPaintPrecision,
                                  resolver: _currentRefResolver, visiting: &visiting)
            liveFill = gen.fill
            liveStroke = gen.stroke
        case .transformed(let t):
            // Drawn by the `.live(.transformed)` arm above; here only so the
            // switch is total.
            ps = t.evaluateWith(precision: _currentPaintPrecision,
                                resolver: _currentRefResolver, visiting: &visiting)
            liveFill = nil
            liveStroke = nil
        }
        var fillOp = 1.0
        var strokeOp = 1.0
        var strokeAlign = StrokeAlign.center
        if outline {
            applyOutlineStyle(ctx)
        } else {
            setFill(ctx, liveFill)
            fillOp = liveFill?.opacity ?? 1.0
            (strokeOp, strokeAlign) = setStroke(ctx, liveStroke)
        }
        if ps.contains(where: { $0.count >= 2 }) {
            ctx.beginPath()
            for ring in ps where ring.count >= 2 {
                ctx.move(to: CGPoint(x: ring[0].0, y: ring[0].1))
                for i in 1..<ring.count {
                    ctx.addLine(to: CGPoint(x: ring[i].0, y: ring[i].1))
                }
                ctx.closePath()
            }
            if !outline && liveFill != nil {
                setElementAlpha(ctx, CGFloat(baseAlpha * fillOp))
                // ⛔ ROW EH. NOT a bare `ctx.fillPath()`, which means winding:
                // these rings are the algorithm layer's own output and it
                // declares them EVEN-ODD (BOOLEAN.md clause 4,
                // `boolResultFillRule`). The bare call stood here until 09/02
                // and refilled every hole a subtractFront cut. A live compound
                // carries no `fillRule` slot -- which is why the 07/26
                // fill-rule wave, whose remedy was to stamp the constant onto
                // the Path ELEMENT the destructive boolean emits, could not
                // reach this arm; `PathFillRuleRenderTests` pins that arm and
                // `LiveFillRuleRenderTests` pins this one. Derived from the
                // constant so the two cannot drift.
                ctx.fillPath(using: cgFillRule(FillRule(boolResultFillRule)))
            }
            if outline || liveStroke != nil {
                setElementAlpha(ctx, CGFloat(baseAlpha * strokeOp))
                // strokeAligned consumes the current path (clip/stroke);
                // the path must be re-traced if both fill and stroke run.
                if !outline && liveFill != nil {
                    ctx.beginPath()
                    for ring in ps where ring.count >= 2 {
                        ctx.move(to: CGPoint(x: ring[0].0, y: ring[0].1))
                        for i in 1..<ring.count {
                            ctx.addLine(to: CGPoint(x: ring[i].0, y: ring[i].1))
                        }
                        ctx.closePath()
                    }
                }
                if outline { ctx.strokePath() } else { strokeAligned(ctx, strokeAlign) }
            }
        }
    }
    ctx.restoreGState()
}

// MARK: - The live transform operation (council 2026-10-16, ruling 4)

/// Draw a `TransformedElem`. Scale Strokes ON draws the child UNDER the
/// matrix, so CoreGraphics strokes in the transformed space (outlined, then
/// scaled, for any matrix). OFF draws a copy of the child whose coordinates
/// are MAPPED through the matrix (`mapElementGeometry`, the same function
/// Release Transform uses), so the stroke keeps its authored width on every
/// edge. The same two drawings as jas_dioxus
/// `emit_transformed`, which maps at the painter instead of the element.
func drawTransformed(_ ctx: CGContext, _ t: TransformedElem, ancestorVis: Visibility,
                     elementScale: Double, ancestorAlpha: Double) {
    if t.scaleStrokes {
        ctx.saveGState()
        applyTransform(ctx, t.matrix)
        drawElement(ctx, t.child, ancestorVis: ancestorVis, elementScale: elementScale,
                    ancestorAlpha: ancestorAlpha)
        ctx.restoreGState()
    } else {
        drawElement(ctx, mapElementGeometry(t.child, t.matrix),
                    ancestorVis: ancestorVis, elementScale: elementScale,
                    ancestorAlpha: ancestorAlpha)
    }
}

// MARK: - Selection overlay drawing

private let selectionColor = CGColor(red: 0, green: 0.47, blue: 1.0, alpha: 1.0)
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
    case .group, .layer:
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
        let ps: BoolPolygonSet
        switch v {
        case .compoundShape(let cs):
            ps = cs.evaluateWith(precision: _currentPaintPrecision,
                                 resolver: _currentRefResolver, visiting: &visiting)
        case .reference(let r):
            ps = r.evaluateWith(precision: _currentPaintPrecision,
                                resolver: _currentRefResolver, visiting: &visiting)
        case .recorded(let rec):
            ps = rec.evaluateWith(precision: _currentPaintPrecision,
                                  resolver: _currentRefResolver, visiting: &visiting)
        case .generated(let gen):
            ps = gen.evaluateWith(precision: _currentPaintPrecision,
                                  resolver: _currentRefResolver, visiting: &visiting)
        case .transformed(let t):
            ps = t.evaluateWith(precision: _currentPaintPrecision,
                                resolver: _currentRefResolver, visiting: &visiting)
        }
        for ring in ps where ring.count >= 2 {
            ctx.move(to: CGPoint(x: ring[0].0, y: ring[0].1))
            for i in 1..<ring.count {
                ctx.addLine(to: CGPoint(x: ring[i].0, y: ring[i].1))
            }
            ctx.closePath()
        }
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
        ctx.beginTransparencyLayer(auxiliaryInfo: nil)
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
        ctx.beginTransparencyLayer(auxiliaryInfo: nil)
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
        ctx.beginTransparencyLayer(auxiliaryInfo: nil)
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

func selectionHandleRects(_ doc: Document, _ path: ElementPath, zoom: CGFloat = 1) -> [CGRect] {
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
    let resolver = IdIndexResolver(index: rebuildIdIndex(doc))
    for (px0, py0) in elem.controlPointPositions(resolvedBy: resolver) {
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
        for (i, r) in selectionHandleRects(doc, path, zoom: handleZoom).enumerated() {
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
    /// Tool to restore when spacebar pass-through to Hand
    /// releases. nil when no Space-held pass-through is active. Per
    /// HAND_TOOL.md §Spacebar pass-through.
    var priorToolForSpacebar: Tool? = nil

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
        // Active tool can override the per-tool cursor (e.g. the type
        // tool hides the cursor when the pointer is inside the text it
        // is currently editing, so the rendered caret is not occluded).
        if let override = tools[onToolRead?() ?? currentTool]?.cursorOverride() {
            switch override {
            case "none":
                addCursorRect(bounds, cursor: CanvasNSView.hiddenCursor)
                return
            case "ibeam":
                addCursorRect(bounds, cursor: NSCursor.iBeam)
                return
            default:
                break
            }
        }
        addCursorRect(bounds, cursor: cursorForTool(onToolRead?() ?? currentTool))
    }

    /// A 1×1 fully-transparent cursor used to "hide" the pointer over the
    /// text being edited without dropping out of the cursor-rect system.
    static let hiddenCursor: NSCursor = {
        let img = NSImage(size: NSSize(width: 1, height: 1))
        return NSCursor(image: img, hotSpot: .zero)
    }()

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
            // Open vs closed hand depends on whether a Hand-tool
            // pan is in flight. Per HAND_TOOL.md §Cursor states.
            // The tool's mode is stored in tool.hand.mode in the
            // Model's StateStore.
            if let model = controller?.model {
                let toolCtx = model.stateStore.evalContext()["tool"] as? [String: Any]
                let handCtx = toolCtx?["hand"] as? [String: Any]
                let mode = handCtx?["mode"] as? String ?? ""
                if mode == "panning" { return NSCursor.closedHand }
            }
            return NSCursor.openHand
        case .zoom:
            // Zoom cursor stays the standard crosshair-with-plus
            // visual; AppKit doesn't have a native zoom-in cursor,
            // so crosshair is the closest match. Alt-flip to a
            // minus-decorated variant is deferred.
            return NSCursor.crosshair
        case .artboard:
            // Artboard cursor is dynamic per ARTBOARD_TOOL.md
            // §Cursor states — varies based on hover_kind / mode /
            // alt_held. Phase 2.1 returns the idle crosshair as the
            // baseline; the dynamic move / copy / 8-direction
            // resize cursor logic lands in a focused follow-up that
            // mirrors the Rust cursor_css_override implementation.
            if let model = controller?.model {
                let toolCtx = model.stateStore.evalContext()["tool"] as? [String: Any]
                let abCtx = toolCtx?["artboard"] as? [String: Any]
                let mode = abCtx?["mode"] as? String ?? ""
                let altHeld = abCtx?["alt_held"] as? Bool ?? false
                let hitHandle = abCtx?["hit_handle_pos"] as? String ?? ""
                let hover = abCtx?["hover_kind"] as? String ?? ""
                func resizeCursor(_ pos: String) -> NSCursor {
                    // AppKit lacks ns/ew/nesw/nwse-resize stocks at
                    // the public API level; return resize-row /
                    // resize-column variants as the closest match
                    // and defer 8-direction custom cursors to a
                    // follow-up.
                    switch pos {
                    case "n", "s": return NSCursor.resizeUpDown
                    case "e", "w": return NSCursor.resizeLeftRight
                    default: return NSCursor.crosshair
                    }
                }
                // During drag — reflect the gesture.
                switch mode {
                case "moving", "moving_pending":
                    return NSCursor.openHand
                case "duplicating", "duplicating_pending":
                    return NSCursor.dragCopy
                case "resizing":
                    return resizeCursor(hitHandle)
                case "creating":
                    return NSCursor.crosshair
                default:
                    break
                }
                // Idle — reflect what's under the pointer.
                if hover.hasPrefix("handle:") {
                    let pos = String(hover.dropFirst("handle:".count))
                    return resizeCursor(pos)
                }
                switch hover {
                case "interior":
                    return altHeld ? NSCursor.dragCopy : NSCursor.openHand
                case "empty":
                    return NSCursor.crosshair
                default:
                    return NSCursor.crosshair
                }
            }
            return NSCursor.crosshair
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
        let priorPaintPrecision = _currentPaintPrecision
        _currentPaintPrecision = controller.map { canvasPaintPrecision(store: $0.model.stateStore) } ?? DEFAULT_PRECISION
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
        // Layer 2: artboard fills (list order, later wins overlaps).
        drawArtboardFills(ctx, document)
        // Layer 3: document element tree. In mask-isolation mode
        // (OPACITY.md §Preview interactions), render only the mask
        // subtree of the isolated element — everything else on the
        // canvas is hidden until the user exits isolation.
        // Culling is active only across this pass; cleared immediately after.
        setCanvasCull(dirtyDoc: cullDirtyDoc, docToDevice: docToDevice)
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
            if isolatedPage { ctx.beginTransparencyLayer(auxiliaryInfo: nil) }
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
                    c.saveGState()
                    c.concatenate(view.inverted())
                    c.setFillColor(canvasBackgroundColor)
                    c.fill(bounds)
                    c.restoreGState()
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
        setCanvasCull(dirtyDoc: nil, docToDevice: .identity)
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
                  let arr = dict["__path__"] as? [Int]
            else { return nil }
            return arr
        }()
        drawSelectionOverlays(ctx, document, keyObjectPath,
                              zoom: CGFloat(controller?.model.zoomLevel ?? 1))
        // Restore the prior resolver now the live-evaluating passes are done.
        setCanvasRefResolver(priorRefResolver)
        _currentPaintPrecision = priorPaintPrecision
        ctx.restoreGState()
        // Active tool overlay (screen-space, post-transform).
        // YamlTool's marquee rect is stored in screen coords so it
        // renders here; TypeTool converts its doc-space caret into
        // screen-space inside its own drawOverlay.
        if let toolCtx = toolContext {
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
        JasLib.hitTestPathCurve(in: document, x: x, y: y)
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
                // Reset fill/stroke defaults
                if let model = controller?.model {
                    model.defaultFill = nil
                    model.defaultStroke = Stroke(color: .black)
                    if !model.document.selection.isEmpty {
                        // Fill + stroke as ONE undo step: withTxn opens the
                        // bracket, each setSelection* (editDocument) joins it.
                        model.withTxn {
                            controller?.setSelectionFill(nil)
                            controller?.setSelectionStroke(Stroke(color: .black))
                        }
                    }
                }
            case "x":
                // Toggle fillOnTop
                if !hasCmd {
                    controller?.model.fillOnTop.toggle()
                } else {
                    super.keyDown(with: event)
                }
            case "X":
                // Swap fill and stroke colors (shift+x, no Cmd). The law is
                // stated once, in Controller.swapFillStrokeColors (the Swift
                // statement of Rust's app_state.rs `swap_fill_stroke`); the
                // fill/stroke widget arrow routes to the same call.
                if !hasCmd {
                    controller?.swapFillStrokeColors()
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
                        selectToolByYamlId(toolStr, fallback: tool)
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

    override func keyUp(with event: NSEvent) {
        // Spacebar pass-through restore: if we're holding a prior
        // tool from a Space-down, restore it on Space-up. Per
        // HAND_TOOL.md §Spacebar pass-through.
        if event.charactersIgnoringModifiers == " ",
           let prior = priorToolForSpacebar {
            priorToolForSpacebar = nil
            // Restore via the store path so the toolbar slot returns to the
            // prior tool (glyph + highlight), not just the canvas.
            selectToolByYamlId(yamlToolString(prior), fallback: prior)
            return
        }
        if let ctx = toolContext, activeTool.onKeyUp(ctx, keyCode: event.keyCode) {
            return
        }
        super.keyUp(with: event)
    }

    override func mouseDown(with event: NSEvent) {
        onFocus?()
        window?.makeFirstResponder(self)
        guard let ctx = toolContext else { return }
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
        if alignKeyObjectPressIntercept(model: ctx.model, store: ctx.model.stateStore,
                                        docX: docX, docY: docY, shift: shift, alt: alt) {
            ensureBlinkTimer()
            return
        }
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
        activeTool.onPress(ctx, x: pt.x, y: pt.y, shift: shift, alt: alt)
        // A key the press deselected is cleared (ALIGN.md §Panel state).
        syncAlignKeyObjectFromSelection(model: ctx.model, store: ctx.model.stateStore)
        ensureBlinkTimer()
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
        EditClipboard.paste(action: "paste", model: model, pasteboard: pasteboard)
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

    override func mouseMoved(with event: NSEvent) {
        guard let ctx = toolContext else { return }
        let pt = convert(event.locationInWindow, from: nil)
        let alt = event.modifierFlags.contains(.option)
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
        activeTool.onMove(ctx, x: pt.x, y: pt.y, shift: false, alt: alt, dragging: false)
        // Cursor override (e.g. "none" inside the edited text) depends on
        // the live pointer position, so invalidate the cursor rects on
        // every move while a tool is editing.
        if activeTool.isEditing() {
            window?.invalidateCursorRects(for: self)
        }
    }

    override func mouseDragged(with event: NSEvent) {
        guard let ctx = toolContext else { return }
        let pt = convert(event.locationInWindow, from: nil)
        let shift = event.modifierFlags.contains(.shift)
        // PATH B: read the LIVE Option modifier here, mirroring how mouseDown /
        // mouseUp already read it for onPress / onRelease. This is the seam that
        // lets the Selection tool's mid-drag alt-copy branch (selection.yaml) fire
        // when the user presses Option AFTER the drag begins.
        let alt = event.modifierFlags.contains(.option)
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
        activeTool.onMove(ctx, x: pt.x, y: pt.y, shift: shift, alt: alt, dragging: true)
    }

    override func mouseUp(with event: NSEvent) {
        guard let ctx = toolContext else { return }
        let pt = convert(event.locationInWindow, from: nil)
        let shift = event.modifierFlags.contains(.shift)
        let alt = event.modifierFlags.contains(.option)
        activeTool.setDocumentFacts(artboardToolFacts(ctx.model))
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

/// Find the first Path or TextPath whose curve is close to (x, y), in
/// document coordinates. The Type-on-Path tool's only route to an existing
/// element: `CanvasNSView` injects this into `ToolContext` as the
/// `hitTestPathCurve` closure, and `TypeOnPathTool.beginPressNoSession`
/// DESTRUCTIVELY converts whatever comes back from it.
///
/// **Lifted out of `CanvasNSView` so a test can reach the PRODUCTION walk.**
/// `ToolContext` takes the hit test as a closure, so a test that supplied its
/// own closure would prove nothing about what ships — and this function is the
/// only guard between the artist's locked artwork and `replaceElement`.
///
/// The twin is jas_dioxus `TypeOnPathTool::hit_test_path_curve`. The two
/// deliberately differ in SEARCH DEPTH — Rust stops at layer children, this
/// port descends one level into Groups — which is an UNRULED divergence
/// awaiting a ruling: no corpus reaches the Type-on-Path tool in either port,
/// so nothing gates which depth is canonical. The lock guards below are written to cover whatever depth this
/// port searches, so a ruling either way moves the loops, not the rule.
func hitTestPathCurve(in document: Document, x: Double, y: Double) -> (ElementPath, Element)? {
    let threshold = hitRadius + 2
    for (li, layer) in document.layers.enumerated() {
        for (ci, child) in layer.children.enumerated() {
            // LOCK IS IMMUTABLE (transcripts/LAYER_STRUCTURE.md §15.1) AND
            // INHERITED (§13), both RULED by JYH 2026-07-28. A locked element
            // must not be REACHED by this tool at all, because reaching it is
            // already the conversion — there is no later refusal point.
            //
            // ONE read per depth, deliberately, matching this port's own
            // `selectAll`: `effectiveLocked` on the CHILD path already folds in
            // the layer's flag, so a layer-level short-circuit above this loop
            // would be redundant — and a redundant guard is one no mutation can
            // turn red, which is how a guard rots. This read is also what skips
            // a locked GROUP whole, so the grandchild read below only ever
            // decides an individually-locked member.
            //
            // MEASURED, each reverted individually: deleting THIS read reds 4;
            // degrading it to the own-flag `child.isLocked` reds the 2 locked-
            // LAYER vectors; deleting the GRANDCHILD read reds exactly 1.
            if document.effectiveLocked([li, ci]) { continue }
            switch child {
            case .path(let v):
                if pathDistanceToPoint(v.d, px: x, py: y) <= threshold {
                    return ([li, ci], child)
                }
            case .textPath(let v):
                if pathDistanceToPoint(v.d, px: x, py: y) <= threshold {
                    return ([li, ci], child)
                }
            case .group(let g):
                for (gi, gc) in g.children.enumerated() {
                    // HONEST NOTE ON WHAT IS WATCHED. Under the child-depth
                    // guard above, `effectiveLocked` here is ALGEBRAICALLY
                    // `gc.isLocked` — measured: degrading it to the own-flag
                    // read alone leaves the WHOLE suite green. The guard is not
                    // redundant (deleting it reds the locked-grandchild vector);
                    // its SPELLING is what no single mutation can see.
                    //
                    // It is kept as the inherited read anyway, and that is
                    // measured too rather than argued: deleting the child-depth
                    // guard alone does NOT red the locked-GROUP vector, because
                    // this fold catches the group's flag on the way down. Do
                    // both — delete the child guard AND degrade this one — and
                    // the locked-GROUP vector goes red with 4 others. So the
                    // spelling is the defence in depth, and it is the one that
                    // survives a Q3 ruling that moves these loops.
                    if document.effectiveLocked([li, ci, gi]) { continue }
                    switch gc {
                    case .path(let v):
                        if pathDistanceToPoint(v.d, px: x, py: y) <= threshold {
                            return ([li, ci, gi], gc)
                        }
                    case .textPath(let v):
                        if pathDistanceToPoint(v.d, px: x, py: y) <= threshold {
                            return ([li, ci, gi], gc)
                        }
                    default: break
                    }
                }
            default: break
            }
        }
    }
    return nil
}

/// Bridges the CoreGraphics-based CanvasNSView into SwiftUI.
struct CanvasRepresentable: NSViewRepresentable {
    let document: Document
    let controller: Controller
    @Binding var currentTool: Tool
    var onFocus: (() -> Void)?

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
        return view
    }

    func updateNSView(_ nsView: CanvasNSView, context: Context) {
        nsView.document = document
        nsView.controller = controller
        nsView.currentTool = currentTool
        nsView.onToolRead = { [self] in self.currentTool }
        nsView.onToolChange = { [self] tool in self.currentTool = tool }
        nsView.onFocus = onFocus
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
