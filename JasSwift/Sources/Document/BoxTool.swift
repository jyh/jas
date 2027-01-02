import Foundation

// The box with handles on a document (specification/BOX.md): where it lies
// round the selection, what a pull and a turn write, and the two commands that
// go back, Restore Drawn Shape and Reset Bounding Box. The arithmetic of the
// box is BoxHandles.swift. Twin of jas_dioxus `document/box_tool.rs`, rule for
// rule.
//
// A pulled or turned element stands in a transformed element that keeps
// strokes. Its `matrix` holds the pulls, its own transform the turns and the
// moves: so a gradient turns with its shape, and one drawn shape has one
// wrapper however often it is pulled.

/// The box round the selection, and the text whose frame it is, when that alone
/// is selected.
struct Boxed {
    let shape: HandleBox
    let frame: ElementPath?
}

/// What the box takes hold of: the selected elements, for a layer its children,
/// for a shape in a transformed element (one of its points is selected) that one,
/// without what is locked or stands in something locked.
func heldByTheBox(_ doc: Document) -> [ElementPath] {
    var out: [ElementPath] = []
    for es in doc.selection {
        var ofIt = [wrapperPath(doc, es.path)]
        if es.path.count == 1 {
            let n = es.path[0] < doc.layers.count ? doc.layers[es.path[0]].children.count : 0
            ofIt = (0..<n).map { [es.path[0], $0] }
        }
        out += ofIt.filter { doc.tryGetElement($0) != nil && !doc.effectiveLocked($0) }
    }
    return uncovered(out)
}

/// Without what is in there twice, itself or by what it stands in.
private func uncovered(_ paths: [ElementPath]) -> [ElementPath] {
    paths.enumerated().filter { i, p in
        !paths.enumerated().contains { j, q in p.starts(with: q) && (q.count < p.count || j < i) }
    }.map(\.element)
}

/// The six numbers of a box's transform and its rectangle, as the tool keeps
/// them for the overlay while a drag goes on.
private func shown(_ b: HandleBox, _ m: Transform) -> [Double] {
    let t = m.multiply(b.toPage), r = b.rect
    return [t.a, t.b, t.c, t.d, t.e, t.f, r.x, r.y, r.width, r.height]
}

/// What a drag that took hold of `hit` (a square's name, or `turn`) at `press`
/// and is at `p` does, onto the document as it was at the press; and how the box
/// lies now. A turn with `alt` leaves the originals and turns copies.
func boxDrag(_ model: Model, hit: String, press: BoxPoint, to p: BoxPoint, shift: Bool, alt: Bool) -> [Double]? {
    guard let boxed = boxed(model.document) else { return nil }
    let shape = boxed.shape, controller = Controller(model: model)
    func write(_ m: Transform) {
        opApply(model, controller, ["op": "transform_box", "matrix": [m.a, m.b, m.c, m.d, m.e, m.f]])
    }
    if hit == "turn" {
        let c = shape.at((0.5, 0.5))
        let angle = dragToRotateAngle(px: press.x, py: press.y, cx: p.x, cy: p.y, rx: c.x, ry: c.y, shift: shift)
        if abs(angle) < 1e-9 { return shown(shape, Transform()) }
        if alt { opApply(model, controller, ["op": "copy_selection", "dx": 0.0, "dy": 0.0]) }
        let m = TransformApply.rotateMatrix(thetaDeg: angle, rx: c.x, ry: c.y)
        write(m)
        return shown(shape, m)
    }
    guard let pull = shape.pull(hit, from: press, to: p, shift: shift, alt: alt, frame: boxed.frame != nil) else { return nil }
    let m = shape.pulled(pull)
    if let path = boxed.frame {
        let r = shape.rect, c = pull.still
        if pull.sx != 1 || pull.sy != 1 {
            opApply(model, controller, [
                "op": "set_text_frame", "path": path,
                "x": c.x + (r.x - c.x) * pull.sx, "y": c.y + (r.y - c.y) * pull.sy,
                "width": r.width * pull.sx, "height": r.height * pull.sy,
            ])
        }
    } else {
        write(m)
    }
    return shown(shape, m)
}

/// The first child that is no transformed element, and what carries its numbers
/// to the parent of `elem`: every matrix and every transform on the way.
private func drawn(_ elem: Element) -> (shape: Element, through: Transform) {
    var through = elem.transform ?? Transform(), at = elem
    while case .live(.transformed(let t)) = at {
        through = through.multiply(t.childToWrapper)
        at = t.child
    }
    return (at, through)
}

/// Whether `t` keeps right angles, within 1e-6 of the lengths, and can be undone.
private func keepsRightAngles(_ t: Transform) -> Bool {
    let p = hypot(t.a, t.b), q = hypot(t.c, t.d)
    return t.inverse() != nil && p > 0 && q > 0 && abs(t.a * t.c + t.b * t.d) <= 1e-6 * p * q
}

/// The box with handles; nil when nothing is selected that could be pulled, or
/// it has no size.
func boxed(_ doc: Document) -> Boxed? {
    let paths = heldByTheBox(doc), resolver = RebuildResolver(document: doc)
    let sized = { (b: BBox) in b.width > 0 || b.height > 0 }
    if paths.count == 1, let elem = doc.tryGetElement(paths[0]) {
        let (shape, own) = drawn(elem)
        let toPage = (accumulatedTransform(doc, paths[0], includeOwn: false) ?? Transform()).multiply(own)
        if keepsRightAngles(toPage) {
            guard let rect = resolvedBoundsWith(shape, resolver, { $0.geometricBounds }), sized(rect) else { return nil }
            var frame: ElementPath?
            if case .text(let t) = shape, t.isAreaText { frame = paths[0] }
            return Boxed(shape: HandleBox(toPage: toPage, rect: rect), frame: frame)
        }
    }
    var all: (l: Double, t: Double, r: Double, b: Double)?
    for path in paths {
        // What shows nothing has no place.
        guard let elem = doc.tryGetElement(path), resolvedBoundsWith(elem, resolver, { $0.geometricBounds }) != nil,
              let b = elementBoxOnPage(doc, path, resolver, { $0.geometricBounds }) else { continue }
        let (r, d) = (b.x + b.width, b.y + b.height)
        all = all.map { (min($0.l, b.x), min($0.t, b.y), max($0.r, r), max($0.b, d)) } ?? (b.x, b.y, r, d)
    }
    guard let all else { return nil }
    let rect: BBox = (all.l, all.t, all.r - all.l, all.b - all.t)
    return sized(rect) ? Boxed(shape: HandleBox(toPage: Transform(), rect: rect), frame: nil) : nil
}

/// `t` with what is only the rest of a rounding taken out of its turn, so that a
/// rect that is only made longer stays one.
private func plain(_ t: Transform) -> Transform {
    let least = 1e-12 * max(abs(t.a), abs(t.d))
    let zero = { (v: Double) in abs(v) <= least ? 0 : v }
    return Transform(a: t.a, b: zero(t.b), c: zero(t.c), d: t.d, e: t.e, f: t.f)
}

/// Whether `t` keeps every length: a move, a turn, a mirror.
private func isRigid(_ t: Transform) -> Bool {
    let near = { (x: Double, y: Double) in abs(x - y) < 1e-9 }
    return near(hypot(t.a, t.b), 1) && near(hypot(t.c, t.d), 1) && near(t.a * t.c + t.b * t.d, 0)
}

/// The radii in the drawn shape: the Scale tool may have put a wrapper of its
/// own round it.
private func scaledCorners(_ elem: Element, _ by: (Double, Double)) -> Element {
    guard case .live(.transformed(var t)) = elem else { return scaleElemCorners(elem, by.0, by.1) }
    t.child = scaledCorners(t.child, by)
    return .live(.transformed(t))
}

/// `elem` under `m`, a transform of its parent's coordinates, as a pull or a
/// turn of the box writes it. `true`: in a new wrapper.
private func under(_ elem: Element, _ m: Transform) -> (Element, Bool) {
    let turn = isRigid(m)
    // The first two columns of what the element's numbers go through, before
    // and after: by as much as each got longer, the radii get shorter.
    let own = drawn(elem).through
    func longer(_ x: Double, _ y: Double) -> Double {
        let was = hypot(x, y), now = hypot(m.a * x + m.c * y, m.b * x + m.d * y)
        return was > 0 && now > 0 ? was / now : 1
    }
    let corners = (longer(own.a, own.b), longer(own.c, own.d))
    var t: TransformedElem
    var joins = false
    // A linked mask grows with the element, so a pull goes round both.
    if case .live(.transformed(let w)) = elem,
       turn || !w.scaleStrokes && !(w.mask?.linked ?? false) && (w.transform.map { $0.inverse() != nil } ?? true) {
        (t, joins) = (w, true)
    } else {
        t = TransformedElem(child: elem.id == nil ? elem : elem.withId(nil), matrix: Transform(), scaleStrokes: false, id: elem.id)
        if let o = elem.transform, o.b != 0 || o.c != 0, keepsRightAngles(o) {
            // A child that is turned already: the wrapper wears the turn and
            // takes it out of the child's, so that a gradient lies as it did.
            let p = hypot(o.a, o.b), q = hypot(o.c, o.d)
            let turned = Transform(a: o.a / p, b: o.b / p, c: o.c / q, d: o.d / q, e: o.e, f: o.f)
            t.matrix = turned.inverse() ?? Transform()
            t.transform = turned
        }
    }
    if turn {
        t.transform = t.transform.map { m.multiply($0) } ?? m
    } else {
        // Inside the wrapper's own transform, which keeps its turn.
        let w = t.transform ?? Transform()
        var pull = plain((w.inverse() ?? Transform()).multiply(m.multiply(w)))
        if pull.b == 0 && pull.c == 0 && (pull.a < 0 || pull.d < 0) {
            // A mirror is a turn over: a gradient turns over with its shape.
            let over = Transform(a: pull.a < 0 ? -1 : 1, b: 0, c: 0, d: pull.d < 0 ? -1 : 1, e: 0, f: 0)
            pull = over.multiply(pull)
            t.transform = w.multiply(over)
        }
        t.matrix = pull.multiply(t.matrix)
        t.child = scaledCorners(t.child, corners)
    }
    return (.live(.transformed(t)), !joins)
}

private typealias Written = (path: ElementPath, elem: Element, steps: [PathRemap])

private func sameKind(_ a: Element?, _ b: Element?) -> Bool {
    switch (a, b) {
    case (.line, .line), (.rect, .rect), (.ellipse, .ellipse), (.polyline, .polyline), (.polygon, .polygon), (.path, .path),
         (.text, .text), (.textPath, .textPath), (.group, .group), (.layer, .layer), (.live, .live), (nil, nil): return true
    default: return false
    }
}

/// Write `new`, the selection taking its elements whole, and keeping the points
/// that were chosen inside them.
private func write(_ model: Model, _ new: [Written]) -> [String] {
    let targets = selectionToIds(model.document)
    var doc = model.document
    for n in new { doc = doc.replaceElement(n.path, with: n.elem) }
    let paths = Set(new.map(\.path)), steps = new.flatMap(\.steps)
    // A point that was chosen in one of them stays chosen in the same shape.
    let now = PathRemap.sequence(steps)
    doc = doc.replacing(selection: doc.selection.compactMap { es in
        if paths.contains(es.path) { return .all(es.path) }
        guard let path = now.mapPath(es.path), let become = doc.tryGetElement(path) else { return nil }
        let same = sameKind(model.document.tryGetElement(es.path), become)
        return same ? ElementSelection(path: path, kind: es.kind) : .all(path)
    })
    if steps.isEmpty { model.editDocument(doc) } else { model.editDocument(doc, remap: .sequence(steps)) }
    return targets
}

/// `transform_box`: a pull or a turn of the box, `m` on the page, on all that it
/// holds. nil for a matrix that changes nothing.
func transformBox(_ model: Model, _ m: Transform) -> [String]? {
    let still = zip([m.a, m.b, m.c, m.d, m.e, m.f], [1, 0, 0, 1, 0, 0]).allSatisfy { abs($0 - $1) < 1e-9 }
    if still { return nil }
    let doc = model.document
    let new: [Written] = heldByTheBox(doc).compactMap { path in
        guard let elem = doc.tryGetElement(path) else { return nil }
        let (out, wrapped) = under(elem, pageMatrixInParent(doc, path, m))
        return (path, out, wrapped ? [.rewrapGroup(path: path, childCount: 1)] : [])
    }
    return new.isEmpty ? nil : write(model, new)
}

/// `set_text_frame`: the frame of the text at `path`, or of the one that the
/// transformed element there holds, in its own numbers. False when there is no
/// text with a frame.
func setTextFrame(_ model: Model, _ path: ElementPath, _ frame: BBox) -> Bool {
    func with(_ elem: Element) -> Element? {
        switch elem {
        case .text(var t) where t.isAreaText:
            (t.x, t.y, t.width, t.height) = frame
            return .text(t)
        case .live(.transformed(var t)):
            guard let child = with(t.child) else { return nil }
            t.child = child
            return .live(.transformed(t))
        default: return nil
        }
    }
    let doc = model.document
    guard let elem = doc.tryGetElement(path).flatMap(with) else { return false }
    model.editDocument(doc.replaceElement(path, with: elem))
    return true
}

/// The outermost transformed elements in the selection, also in selected groups
/// and layers, and not what is locked. Topmost first, so that one can be
/// replaced without moving the next.
private func transformed(_ doc: Document) -> [ElementPath] {
    var out: [ElementPath] = []
    func walk(_ elem: Element, _ path: ElementPath) {
        if elem.isLocked { return }
        switch elem {
        case .live(.transformed): out.append(path)
        case .group(let g): for (i, c) in g.children.enumerated() { walk(c, path + [i]) }
        case .layer(let l): for (i, c) in l.children.enumerated() { walk(c, path + [i]) }
        default: break
        }
    }
    for path in doc.selection.map({ wrapperPath(doc, $0.path) }) where !doc.effectiveLocked(path) {
        if let elem = doc.tryGetElement(path) { walk(elem, path) }
    }
    return uncovered(out).sorted { $1.lexicographicallyPrecedes($0) }
}

/// Whether Restore Drawn Shape would do something.
public func hasDrawnShape(_ doc: Document) -> Bool { !transformed(doc).isEmpty }

/// Whether `worn` needs a group round what takes the wrapper's place: the rule
/// of `wearing`, which the paths have to follow.
private func wearsAGroup(_ worn: TransformedElem, _ mode: BlendMode) -> Bool {
    worn.mask != nil || mode != .normal && (worn.opacity < 1 || worn.blendMode != .normal)
}

/// What a wrapper under `above` wore, without its transform, and its mask where
/// it was seen.
private func unmoved(_ w: TransformedElem, _ above: Transform) -> TransformedElem {
    var out = w
    out.transform = nil
    guard let mask = w.mask else { return out }
    if mask.linked {
        let there = above.multiply(w.transform ?? Transform())
        if there != Transform() { out.mask = mask.withSubtree(mask.subtreeElement.withTransformPremultiplied(there)) }
    } else {
        out.mask = Mask(subtreeElement: mask.subtreeElement, clip: mask.clip, invert: mask.invert, disabled: mask.disabled,
                        linked: false, unlinkTransform: above.multiply(mask.unlinkTransform ?? Transform()))
    }
    return out
}

/// `t`'s drawn shape, wearing what the wrappers wore, with its middle where it
/// was seen; and how the paths follow.
private func restored(_ t: TransformedElem, _ path: ElementPath, _ doc: Document) -> Written {
    let (shape, through) = drawn(.live(.transformed(t)))
    let before = shape.transform ?? Transform()
    // A radius keeps the size that it shows.
    func grown(_ a: Double, _ b: Double, _ c: Double, _ d: Double) -> Double {
        hypot(c, d) > 0 ? hypot(a, b) / hypot(c, d) : 1
    }
    var out = scaleElemCorners(shape, grown(through.a, through.b, before.a, before.b), grown(through.c, through.d, before.c, before.d))
    if let b = resolvedBoundsWith(shape, RebuildResolver(document: doc), { $0.geometricBounds }) {
        let (x, y) = (b.x + b.width / 2, b.y + b.height / 2)
        let now = through.applyPoint(x, y), was = before.applyPoint(x, y)
        out = EditClipboard.translateElement(out, dx: now.0 - was.0, dy: now.1 - was.1)
    }
    // What each wrapper wore, and what lay above it.
    var worn: [TransformedElem] = [], next: TransformedElem? = t, above = Transform()
    while let u = next {
        worn.append(unmoved(u, above))
        above = above.multiply(u.transform ?? Transform()).multiply(u.matrix)
        if case .live(.transformed(let v)) = u.child { next = v } else { next = nil }
    }
    var steps: [PathRemap] = []
    for (deep, w) in worn.enumerated().reversed() {
        if !wearsAGroup(w, out.blendMode) {
            steps.append(.unpackGroup(path: path + Array(repeating: 0, count: deep), childCount: 1))
        }
        out = wearing(w, out, transform: nil)
    }
    return (path, out, steps)
}

/// `restore_drawn_shape`: every transformed element that is selected, also in a
/// selected group, gives its place to the shape that was drawn. nil when there
/// is none.
func restoreDrawnShape(_ model: Model) -> [String]? {
    let doc = model.document
    let new: [Written] = transformed(doc).compactMap { path in
        guard case .live(.transformed(let t))? = doc.tryGetElement(path) else { return nil }
        return restored(t, path, doc)
    }
    return new.isEmpty ? nil : write(model, new)
}

/// `elem` with the turn of its box worked into its numbers, looking as it did;
/// nil when its box is upright in its parent, or its numbers cannot hold it.
private func upright(_ elem: Element) -> Element? {
    let (shape, t) = drawn(elem)
    let turned = abs(t.b) + abs(t.c) > 1e-9 * (hypot(t.a, t.b) + hypot(t.c, t.d))
    if !keepsRightAngles(t) || !turned || keepsItsOperation(shape) { return nil }
    var flat = elem
    while case .live(.transformed(let w)) = flat {
        flat = w.released()
        // A mask or a mode asked for a group round it: that holds no turn.
        if case .group = flat { return nil }
    }
    // A brush lies along the page's directions and would change its look.
    switch flat {
    case .rect, .ellipse, .line, .polyline, .polygon: break
    case .path(let p) where p.strokeBrush == nil: break
    default: return nil
    }
    guard let m = flat.transform else { return flat }
    // An uneven scale draws the line uneven, which no number can say.
    let long = hypot(m.a, m.b)
    if flat.stroke != nil && !(abs(long - hypot(m.c, m.d)) <= 1e-9 * long && keepsRightAngles(m)) { return nil }
    var round = flat
    if case .ellipse(let e) = flat {
        // An ellipse holds its turn in a transform, and its box would stay
        // turned: it becomes the path that it is.
        func half(_ x: Double) -> PathCommand {
            .arcTo(rx: e.rx, ry: e.ry, rotation: 0, largeArc: false, sweep: true, x: x, y: e.cy)
        }
        round = .path(Path(d: [.moveTo(e.cx + e.rx, e.cy), half(e.cx - e.rx), half(e.cx + e.rx), .closePath],
                           fill: e.fill, stroke: e.stroke, widthPoints: [], opacity: e.opacity, transform: e.transform,
                           locked: e.locked, visibility: e.visibility, blendMode: e.blendMode, mask: e.mask,
                           fillGradient: e.fillGradient, strokeGradient: e.strokeGradient,
                           strokeBrush: nil, strokeBrushOverrides: nil, toolOrigin: nil,
                           name: e.name, id: e.id, fillRule: .nonzero))
    }
    var out = mapElementGeometry(round, Transform())
    let old = gradientBBox(flat), new = gradientBBox(out)
    if let g = flat.fillGradient { out = withFillGradient(out, fillGradient: keptInPlace(g, old: old, new: new, through: m)) }
    if let g = flat.strokeGradient { out = withStrokeGradient(out, strokeGradient: keptInPlace(g, old: old, new: new, through: m)) }
    return out
}

/// Whether the Selection tool shows the box: View > Show Bounding Box.
func showsBoundingBox() -> Bool {
    jsonBool((Preferences.current()?["selection"] as? [String: Any])?["show_bounding_box"]) ?? true
}

/// Whether Reset Bounding Box would do something.
public func hasTurnedBox(_ doc: Document) -> Bool {
    heldByTheBox(doc).contains { doc.tryGetElement($0).flatMap(upright) != nil }
}

/// `reset_box`: the box of each selected element upright, and the drawing as it
/// was. nil when none can be made so.
func resetBox(_ model: Model) -> [String]? {
    let doc = model.document
    let new: [Written] = heldByTheBox(doc).compactMap { path in
        guard var elem = doc.tryGetElement(path), let out = upright(elem) else { return nil }
        var deep = 0
        while case .live(.transformed(let t)) = elem { (elem, deep) = (t.child, deep + 1) }
        return (path, out, (0..<deep).reversed().map {
            .unpackGroup(path: path + Array(repeating: 0, count: $0), childCount: 1)
        })
    }
    return new.isEmpty ? nil : write(model, new)
}
