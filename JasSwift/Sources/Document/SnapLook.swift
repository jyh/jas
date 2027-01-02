import Foundation

// Smart Snapping, the drawing: what lies around that something can catch on,
// and the box of what moves (specification/SNAPPING.md). The geometry is in
// Snapping.swift, the part of the tools in SnapHost.swift. Twin of jas_dioxus
// `document/snap.rs`.

/// Snapping as the app has it now; the canvas puts it into the model before each
/// event of the pointer. None there: it is off, or its key is held.
struct Snapping: Equatable {
    /// From how many dots of the screen something catches.
    let reach: Double
    /// Measure with the line's width, as Align's Use Preview Bounds.
    let painted: Bool

    private static var settings: [String: Any]? { Preferences.current()?["smart_guides"] as? [String: Any] }

    /// Whether View > Smart Snapping has its tick.
    static func isOn() -> Bool { jsonBool(settings?["enabled"]) ?? true }

    /// By the settings of the app; `free` while the key is held that lets go.
    static func now(free: Bool, painted: Bool) -> Snapping? {
        guard let set = settings, !free, isOn() else { return nil }
        let reach = jsonNumber(set["snap_threshold_px"]) ?? 8
        return reach > 0 ? Snapping(reach: reach, painted: painted) : nil
    }

    fileprivate func leaf(_ e: Element) -> BBox { painted ? e.bounds : e.geometricBounds }
}

private func union(_ a: SnapEdges?, _ b: SnapEdges?) -> SnapEdges? {
    guard let a, let b else { return a ?? b }
    return SnapEdges(min(a.l, b.l), min(a.t, b.t), max(a.r, b.r), max(a.b, b.b))
}

private func edges(_ a: Artboard) -> SnapEdges { SnapEdges(a.x, a.y, a.x + a.width, a.y + a.height) }

private func seen(_ e: SnapEdges, in window: SnapEdges) -> Bool {
    e.l <= window.r && e.r >= window.l && e.t <= window.b && e.b >= window.t
}

/// What a group or a layer holds; nil of everything else.
private func held(_ elem: Element) -> [Element]? {
    switch elem {
    case .group(let g): return g.children
    case .layer(let l): return l.children
    default: return nil
    }
}

/// Whether `elem` holds something hidden at any depth, a transformed element
/// seen as one thing.
private func hidesSome(_ elem: Element) -> Bool {
    held(elem)?.contains { $0.visibility == .invisible || hidesSome($0) } ?? false
}

/// What the walk through the drawing needs to know.
struct SnapLook {
    let doc: Document
    /// What moves; what it holds gives nothing.
    let moving: [ElementPath]
    /// The originals stay and copies move: then they count too.
    let copy: Bool
    /// The container that a person works in.
    let entered: ElementPath?
    /// The window, on the page.
    let window: SnapEdges
    let snapping: Snapping
    /// Look for points too.
    let points: Bool

    /// The box of what shows of the thing at `path`, on the page.
    private func box(_ path: ElementPath, _ elem: Element, _ resolver: ElementResolver) -> SnapEdges? {
        if let children = held(elem), hidesSome(elem) {
            return children.enumerated().filter { $0.element.visibility != .invisible }
                .reduce(nil) { union($0, box(path + [$1.offset], $1.element, resolver)) }
        }
        guard resolvedBoundsWith(elem, resolver, snapping.leaf) != nil,
              let b = elementBoxOnPage(doc, path, resolver, snapping.leaf),
              [b.x, b.y, b.width, b.height].allSatisfy(\.isFinite) else { return nil }
        return SnapEdges(b.x, b.y, b.x + b.width, b.y + b.height)
    }

    /// The box round all that moves.
    func moved() -> SnapEdges? {
        let resolver = RebuildResolver(document: doc)
        return moving.reduce(nil) { all, p in doc.tryGetElement(p).map { union(all, box(p, $0, resolver)) } ?? all }
    }

    /// All that something can catch on.
    func around() -> SnapAround {
        var out = SnapAround()
        let resolver = RebuildResolver(document: doc)
        for a in doc.artboards where seen(edges(a), in: window) { out.add(edges(a)) }
        for (i, layer) in doc.layers.enumerated() {
            things([i], .layer(layer), resolver, &out)
            if points { pointsOf([i], .layer(layer), nil, &out) }
        }
        return out
    }

    private func things(_ path: ElementPath, _ elem: Element, _ resolver: ElementResolver, _ out: inout SnapAround) {
        if elem.visibility == .invisible || (moving.contains(path) && !copy) { return }
        var divided = entered?.starts(with: path) ?? false
        if case .layer = elem { divided = true }
        divided = divided || moving.contains { $0.count > path.count && $0.starts(with: path) }
        var children = held(elem)
        if case .live(.transformed(let t)) = elem { children = [t.child] }
        if divided, let children {
            for (i, child) in children.enumerated() { things(path + [i], child, resolver, &out) }
            return
        }
        if let e = box(path, elem, resolver), seen(e, in: window) { out.add(e) }
    }

    /// The control points of the drawn shapes, each where it is seen.
    private func pointsOf(_ path: ElementPath, _ elem: Element, _ frame: Transform?, _ out: inout SnapAround) {
        if elem.visibility == .invisible { return }
        // The points that move; all of them where the shape does.
        var goAlong: SortedCps?
        if moving.contains(path), !copy {
            guard case .partial(let cps)? = doc.selection.first(where: { drawnPath(doc, $0.path) == path })?.kind else { return }
            goAlong = cps
        }
        let under = { (outer: Transform?, inner: Transform?) in outer.map { o in inner.map { o.multiply($0) } ?? o } ?? inner }
        var children = held(elem)
        if case .live(.transformed(let t)) = elem, reachesIn(t) { children = [t.child] }
        if let children {
            let inner = under(frame, elem.childFrameTransform)
            for (i, child) in children.enumerated() { pointsOf(path + [i], child, inner, &out) }
            return
        }
        switch elem {
        case .line, .rect, .ellipse, .polyline, .polygon, .path: break
        default: return
        }
        let full = under(frame, elem.transform)
        for (i, local) in elem.controlPointPositions.enumerated() where !(goAlong?.contains(i) ?? false) {
            let p = full.map { $0.applyPoint(local.0, local.1) } ?? local
            if p.0.isFinite, p.1.isFinite, seen(SnapEdges(p.0, p.1, p.0, p.1), in: window) { out.points.append((p.0, p.1)) }
        }
    }
}

/// The artboards alone, without those that move.
func snapAroundArtboards(_ doc: Document, moving: [String], copy: Bool, window: SnapEdges) -> SnapAround {
    var out = SnapAround()
    for a in doc.artboards where (copy || !moving.contains(a.id)) && seen(edges(a), in: window) { out.add(edges(a)) }
    return out
}

/// The box round the artboards with these ids.
func snapArtboardsBox(_ doc: Document, _ ids: [String]) -> SnapEdges? {
    doc.artboards.filter { ids.contains($0.id) }.reduce(nil) { union($0, edges($1)) }
}
