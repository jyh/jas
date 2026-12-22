import Foundation

// The Gradient tool on a document (transcripts/GRADIENT_TOOL.md): which
// elements it edits, which handle a press takes, what a drag writes, and what
// the overlay draws. Twin of jas_dioxus `interpreter/gradient_tool.rs`. The
// arithmetic of the handles is Algorithms/GradientHandles.swift, in the space of
// an element's own box; here points are the PAGE's, and go through the
// transforms of the element and of what holds it.

/// One element that the tool edits: a leaf that can hold a gradient, with the
/// transform from its own space to the page and back.
private struct Edited {
    let path: ElementPath
    let elem: Element
    let toPage: Transform
    let fromPage: Transform

    func page(_ p: GradientPoint) -> GradientPoint { toPage.applyPoint(p.x, p.y) }
    func own(_ p: GradientPoint) -> GradientPoint { fromPage.applyPoint(p.x, p.y) }
}

private func active(_ e: Element, _ fillOnTop: Bool) -> Gradient? { fillOnTop ? e.fillGradient : e.strokeGradient }

private func with(_ e: Element, _ fillOnTop: Bool, _ g: Gradient) -> Element {
    fillOnTop ? withFillGradient(e, fillGradient: g) : withStrokeGradient(e, strokeGradient: g)
}

/// The selected elements that the tool edits, a selected group's members among
/// them. Not a locked or a hidden one, nor what such a one holds, nor one whose
/// transform cannot be undone.
private func edited(_ doc: Document, _ fillOnTop: Bool) -> [Edited] {
    var out: [Edited] = []
    func walk(_ elem: Element, _ path: ElementPath) {
        if elem.isLocked || elem.visibility == .invisible { return }
        let children: [Element]
        switch elem {
        case .group(let g): children = g.children
        case .layer(let l): children = l.children
        default:
            // An element that cannot hold a gradient is the same with one.
            guard active(with(elem, fillOnTop, seedGradient(nil)), fillOnTop) != nil else { return }
            let toPage = accumulatedTransform(doc, path, includeOwn: true) ?? Transform()
            if let fromPage = toPage.inverse() {
                out.append(Edited(path: path, elem: elem, toPage: toPage, fromPage: fromPage))
            }
            return
        }
        for (i, c) in children.enumerated() { walk(c, path + [i]) }
    }
    for es in doc.selection {
        if let elem = doc.tryGetElement(es.path) { walk(elem, es.path) }
    }
    return out
}

/// The one element whose handles are shown, with its gradient.
private func target(_ doc: Document, _ fillOnTop: Bool) -> (Edited, Gradient)? {
    let all = edited(doc, fillOnTop)
    guard all.count == 1, let g = active(all[0].elem, fillOnTop) else { return nil }
    return (all[0], g)
}

/// The handle under the page point `p`, within `reach` of it on the page.
func gradientHandleAt(_ doc: Document, fillOnTop: Bool, _ p: GradientPoint, reach: Double, alt: Bool) -> GradientHandle? {
    guard let (one, g) = target(doc, fillOnTop) else { return nil }
    return gradientHandleHit(gradientHandles(g, gradientBBox(one.elem)).mapValues(one.page), p, reach: reach, alt: alt)
}

/// Write what a drag from `press` to `p` says onto `model`, whose document is as
/// it was at the press. `handle` nil: the drag began on no handle, and says the
/// gradient of every edited element anew, on its own box; a solid colour or none
/// becomes a gradient first, by the panel's promotion.
func gradientDragTo(_ model: Model, fillOnTop: Bool, handle: GradientHandle?,
                    press: GradientPoint, to p: GradientPoint, shift: Bool, reach: Double) {
    let doc = model.document
    var written: [(ElementPath, Element)] = []
    if let handle {
        guard let (one, g) = target(doc, fillOnTop) else { return }
        // How far `reach` goes in the element's own space, whichever way.
        let scale = abs(one.fromPage.a * one.fromPage.d - one.fromPage.b * one.fromPage.c).squareRoot()
        if let new = gradientDrag(g, gradientBBox(one.elem), handle, press: one.own(press), to: one.own(p),
                                  shift: shift, near: reach * scale) {
            written = [(one.path, with(one.elem, fillOnTop, new))]
        }
    } else {
        for one in edited(doc, fillOnTop) {
            let g = memberGradient(one.elem, fillOnTop: fillOnTop)
            if let new = gradientAnew(g, gradientBBox(one.elem), press: one.own(press), to: one.own(p), shift: shift) {
                written.append((one.path, with(one.elem, fillOnTop, new)))
            }
        }
    }
    let changed = written.filter { doc.getElement($0.0) != $0.1 }
    if !changed.isEmpty {
        model.editDocument(changed.reduce(doc) { $0.replaceElement($1.0, with: $1.1) })
    }
}

/// What the overlay draws, on the page: the handles, and a radial's oval as a
/// closed run of points.
struct GradientShown {
    let linear: Bool
    let places: [GradientHandle: GradientPoint]
    let oval: [GradientPoint]
}

/// The handles of the one selected element; nil when there is not one, or it has
/// no gradient that has handles.
func gradientShown(_ doc: Document, fillOnTop: Bool) -> GradientShown? {
    guard let (one, g) = target(doc, fillOnTop) else { return nil }
    let own = gradientHandles(g, gradientBBox(one.elem))
    guard !own.isEmpty else { return nil }
    var oval: [GradientPoint] = []
    if let c = own[.center], let u = own[.first], let v = own[.second] {
        let points = 72
        oval = (0..<points).map { i in
            let t = 2.0 * Double.pi * Double(i) / Double(points)
            return one.page((c.x + (u.x - c.x) * cos(t) + (v.x - c.x) * sin(t),
                             c.y + (u.y - c.y) * cos(t) + (v.y - c.y) * sin(t)))
        }
    }
    return GradientShown(linear: g.type == .linear, places: own.mapValues(one.page), oval: oval)
}
