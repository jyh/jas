/// Selection → Properties panel X/Y/W/H mirror (decision-5 Part B.1).
///
/// The Properties panel shows the selection's EVALUATED bounding box — each
/// element's geometric bbox mapped through its own transform and every ancestor
/// (group / layer) transform, then axis-aligned and unioned. This is the
/// effective geometry after any live scale / rotate / shear transform, in
/// document points. Mirrors the Python `selection_evaluated_bounds` and the
/// selection-highlight transform chain (`selectionHandleRects`), so the panel
/// numbers match the visible selection box.
///
/// Display-only — `propertiesPanelLiveOverrides` is merged into the panel render
/// scope in DockPanelView.buildPanelCtx (pull model, like the color / stroke
/// panels), never written to the selection. Keys are prop_-prefixed to match
/// properties.yaml (avoiding a leaf-key collision with the Color panel's y / h
/// in renderers that share one override map).

import Foundation

/// Path children, including a Transformed wrapper's single child (route 4
/// slice 3b); see `Element.pathChildren`.
private func propChildren(_ e: Element) -> [Element] { e.pathChildren }

/// Document-space AABB of the element at `path` (its own + ancestor transforms
/// folded into the geometric-bounds corners). `nil` when `path` does not resolve.
///
/// `public` so the AlgorithmRoundtrip target can drive it. `Element.bounds`
/// ignores `transform` entirely (measured: a rect with translate(100,50)
/// reports [0,0,10,10] in both ports), so the `element_bounds` family reached
/// no transform-folding code at all; the `element_evaluated_bounds` family
/// gates this function instead (CORPUS_CENSUS.md 5.1).
public func elementEvaluatedBBox(_ doc: Document, _ path: ElementPath) -> BBox? {
    // One element. A reader of many makes one resolver and calls
    // `elementBoxOnPage`: an index for each element took the square of the
    // drawing's size each time the panels were drawn (row 566).
    elementBoxOnPage(doc, path, RebuildResolver(document: doc)) { $0.geometricBounds }
}

/// ``elementEvaluatedBBox(_:_:)`` with the resolver and the leaf measurement
/// the caller's: Align reads many elements at once, and either leaf under its
/// Use Preview Bounds flag. Mirrors Rust `element_box_on_page`.
func elementBoxOnPage(
    _ doc: Document, _ path: ElementPath, _ resolver: ElementResolver, _ leaf: (Element) -> BBox
) -> BBox? {
    guard !path.isEmpty, path[0] < doc.layers.count else { return nil }
    var node: Element = .layer(doc.layers[path[0]])
    var ancestors: [Transform?] = []  // outermost (layer) first
    if path.count > 1 {
        ancestors.append(node.transform)
        for idx in path[1..<path.count - 1] {
            let kids = propChildren(node)
            guard idx < kids.count else { return nil }
            node = kids[idx]
            ancestors.append(node.childFrameTransform)
        }
        let kids = propChildren(node)
        guard let last = path.last, last < kids.count else { return nil }
        node = kids[last]
    }
    // RESOLVEDBOUNDS: resolve the kinds whose geometry lives behind an id, so a
    // placed symbol instance reports the box it OCCUPIES rather than the zero
    // box its own struct carries.
    //
    // `nil` means it occupies nothing (a dangling instance, or a group of
    // them). There is no honest box, and the zero box is what this function has
    // always returned for "nothing to show" — kept, so only the resolvable case
    // changes.
    let b = resolvedBoundsWith(node, resolver, leaf)
        ?? (x: 0, y: 0, width: 0, height: 0)
    // Apply innermost-first: the element's own transform, then each ancestor
    // outward (layer last) — matching the rendered combined CTM.
    let chain: [Transform?] = [node.transform] + ancestors.reversed()
    var minX = Double.infinity, minY = Double.infinity
    var maxX = -Double.infinity, maxY = -Double.infinity
    let x0 = b.x, y0 = b.y
    let x1 = b.x + b.width, y1 = b.y + b.height
    let corners: [(Double, Double)] = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    for (cx, cy) in corners {
        var px = cx, py = cy
        for t in chain { if let t = t { (px, py) = t.applyPoint(px, py) } }
        minX = min(minX, px); minY = min(minY, py)
        maxX = max(maxX, px); maxY = max(maxY, py)
    }
    return (minX, minY, maxX - minX, maxY - minY)
}

/// The combined transform mapping `path`'s LOCAL space to DOCUMENT space: the
/// element's own transform with every ancestor (group / layer) transform
/// applied outward, layer last.
///
/// `includeOwn: false` stops at the element's PARENT — the space a move that
/// rides on the element's own `transform` is already expressed in (see
/// `Controller.movesInParentSpace`).
///
/// It walks the SAME chain as `elementEvaluatedBBox` above, so a delta
/// converted with this and a bbox measured there agree about what document
/// space is. Returns `nil` when nothing on the path carries a transform (the
/// common case, which keeps the untransformed move bit-for-bit unchanged) or
/// when `path` does not resolve. Twin: the reference's `_accumulated_transform`
/// and Rust's `accumulated_transform`.
public func accumulatedTransform(
    _ doc: Document, _ path: ElementPath, includeOwn: Bool
) -> Transform? {
    guard !path.isEmpty, path[0] < doc.layers.count else { return nil }
    var node: Element = .layer(doc.layers[path[0]])
    var ancestors: [Transform?] = []  // outermost (layer) first
    if path.count > 1 {
        ancestors.append(node.transform)
        for idx in path[1..<path.count - 1] {
            let kids = propChildren(node)
            guard idx < kids.count else { return nil }
            node = kids[idx]
            ancestors.append(node.childFrameTransform)
        }
        let kids = propChildren(node)
        guard let last = path.last, last < kids.count else { return nil }
        node = kids[last]
    }
    // Innermost first, then each ancestor outward — the painter's CTM.
    let chain: [Transform?] = [includeOwn ? node.transform : nil] + ancestors.reversed()
    var combined: Transform?
    for case let t? in chain {
        combined = combined.map { t.multiply($0) } ?? t
    }
    return combined
}

/// The element at `path`, moved by (dx, dy) on the PAGE, or `nil` when the path
/// does not resolve: the offset is turned back through every ancestor, then
/// through the element's own transform. A frame with no inverse leaves it as it
/// is. Mirrors Rust `element_moved_on_page`.
func elementMovedOnPage(_ doc: Document, _ path: ElementPath, dx: Double, dy: Double) -> Element? {
    guard let elem = doc.tryGetElement(path) else { return nil }
    guard let inv = accumulatedTransform(doc, path, includeOwn: false)?.inverse() else {
        return elem.translated(dx: dx, dy: dy)
    }
    return elem.translated(dx: inv.a * dx + inv.c * dy, dy: inv.b * dx + inv.d * dy)
}

/// Map a DOCUMENT-space delta into the LOCAL space of the element at `path`,
/// through the inverse of its full frame. Only the linear part takes part (a
/// translation moves points, never the vectors between them). Unchanged when
/// nothing on the path carries a transform or the frame is singular. Twin of
/// Rust `document_delta_to_path_local`.
public func documentDeltaToPathLocal(
    _ doc: Document, _ path: ElementPath, _ dx: Double, _ dy: Double
) -> (Double, Double) {
    guard let inv = accumulatedTransform(doc, path, includeOwn: true)?.inverse() else { return (dx, dy) }
    return (inv.a * dx + inv.c * dy, inv.b * dx + inv.d * dy)
}

/// Map a DOCUMENT-space point into the LOCAL space of the element at `path`,
/// through the full affine inverse of its frame. Unchanged when nothing on the
/// path carries a transform or the frame is singular. Twin of Rust
/// `document_point_to_path_local`.
public func documentPointToPathLocal(
    _ doc: Document, _ path: ElementPath, _ x: Double, _ y: Double
) -> (Double, Double) {
    guard let inv = accumulatedTransform(doc, path, includeOwn: true)?.inverse() else { return (x, y) }
    return inv.applyPoint(x, y)
}

/// Union AABB of every selected element's evaluated bbox, document space.
/// `(0, 0, 0, 0)` when the selection is empty or nothing resolves.
func selectionEvaluatedBounds(_ doc: Document) -> BBox {
    var minX = Double.infinity, minY = Double.infinity
    var maxX = -Double.infinity, maxY = -Double.infinity
    var any = false
    let resolver = DocResolver(doc)
    for es in doc.selection {
        if let b = elementBoxOnPage(doc, es.path, resolver, { $0.geometricBounds }) {
            any = true
            minX = min(minX, b.x); minY = min(minY, b.y)
            maxX = max(maxX, b.x + b.width); maxY = max(maxY, b.y + b.height)
        }
    }
    if !any { return (0, 0, 0, 0) }
    return (minX, minY, maxX - minX, maxY - minY)
}

/// Display rotation angle (degrees, rounded to 2 decimals) of `t` for the
/// Properties panel. Canonicalises `-0.0` to `0.0` and any half turn rounding
/// to `-180.0` to `+180.0`, so `rotate(180)`, two quarter turns, `180`, and
/// `-180` all read `180`.
private func propRotationDeg(_ t: Transform) -> Double {
    let raw = -atan2(t.b, t.a) * (180 / Double.pi)
    let r = (raw * 100).rounded() / 100
    if r == 0 { return 0 }
    if r == -180 { return 180 }
    return r
}

public func propertiesPanelLiveOverrides(model: Model) -> [String: Any] {
    let doc = model.document
    let b = selectionEvaluatedBounds(doc)
    func r2(_ v: Double) -> Double { (v * 100).rounded() / 100 }
    // Part B.3: rotation / shear / opacity / blend are what the selected
    // elements share, each compared as shown; a field that differs is blank
    // (ruled 2026-12-29). Defaults 0deg / 0deg / 100% / normal.
    let elems = doc.selection.compactMap { doc.tryGetElement($0.path) }
    func shared<T: Equatable>(_ standard: T, _ get: (Element) -> T) -> T? {
        guard let first = elems.first.map(get) else { return standard }
        return elems.dropFirst().allSatisfy { get($0) == first } ? first : nil
    }
    return ["prop_x": r2(b.x), "prop_y": r2(b.y),
            "prop_w": r2(b.width), "prop_h": r2(b.height),
            "prop_rotation": shared(0.0) { $0.transform.map(propRotationDeg) ?? 0 } ?? NSNull(),
            "prop_shear": shared(0.0) { r2($0.transform.map(propShearAngle) ?? 0) } ?? NSNull(),
            "prop_opacity": shared(100.0) { r2($0.opacity * 100) } ?? NSNull(),
            // A select has no null: its blank is the empty word.
            "prop_blend": shared("normal") { $0.blendMode.rawValue } ?? ""]
}

/// The Opacity panel's two fields as the selection has them: what its elements
/// share, a blank where they differ (OPACITY.md, Multi-selection). Empty with
/// nothing selected: the panel's own values stand. Twin: Rust `opacity_values`.
func opacityPanelLiveOverrides(model: Model) -> [String: Any] {
    guard !model.document.selection.isEmpty else { return [:] }
    let shown = propertiesPanelLiveOverrides(model: model)
    return ["opacity": shown["prop_opacity"] ?? NSNull(), "blend_mode": shown["prop_blend"] ?? ""]
}

// MARK: - Part B.2: editing (apply a field edit back to the selection)

/// AABB of `local`'s four corners mapped through `m`. One copy:
/// `Geometry.aabbThrough` (it also carries the A6 §3.3 mask-bbox contract,
/// so a drift here would split the panel from the renderer).
private func propAABB(_ local: BBox, _ m: Transform) -> BBox {
    aabbThrough(local, m)
}

/// Scale local axes by (rx, ry) keeping the evaluated bbox top-left fixed.
private func propScaledTransform(_ mat: Transform, _ local: BBox,
                                 _ rx: Double, _ ry: Double) -> Transform {
    // mat.multiply(scale) applies scale first (local), then mat (M·S).
    let scaled = mat.multiply(Transform(a: rx, b: 0, c: 0, d: ry, e: 0, f: 0))
    let old = propAABB(local, mat)
    let new = propAABB(local, scaled)
    return Transform(a: scaled.a, b: scaled.b, c: scaled.c, d: scaled.d,
                     e: scaled.e + (old.x - new.x), f: scaled.f + (old.y - new.y))
}

/// Decomposed shear angle of `mat` in DEGREES (M = R·ShearX(k)·Scale),
/// returning `-atan(k)` so positive horizontal shear matches `SHEAR_TOOL.md`
/// (`c = -tan(angle)`, points above the ref slide RIGHT).
private func propShearAngle(_ mat: Transform) -> Double {
    let sx = (mat.a * mat.a + mat.b * mat.b).squareRoot()
    let det = mat.a * mat.d - mat.b * mat.c
    if sx == 0 || det == 0 { return 0 }
    let k = (mat.a * mat.c + mat.b * mat.d) / det
    let deg = -atan(k) * (180 / Double.pi)
    return deg == 0 ? 0 : deg
}

/// Set rotation to `deg` (keeping decomposed scale AND shear) about the
/// evaluated bbox center. Upgraded from the shear-free form: `sy` is now
/// det-based and the c/d columns carry the shear factor `k`. For `k == 0`
/// this is byte-identical to the old formula, so rotation-only behaviour
/// (and its tests) is unchanged.
private func propRotatedTransform(_ mat: Transform, _ local: BBox,
                                  _ deg: Double) -> Transform {
    let sx = (mat.a * mat.a + mat.b * mat.b).squareRoot()
    let det = mat.a * mat.d - mat.b * mat.c
    let sy = sx != 0 ? det / sx : 0
    let k = det != 0 ? (mat.a * mat.c + mat.b * mat.d) / det : 0
    let rad = (-deg) * (Double.pi / 180)
    let ca = cos(rad), sa = sin(rad)
    let rotated = Transform(a: sx * ca, b: sx * sa,
                            c: sy * (k * ca - sa), d: sy * (k * sa + ca),
                            e: mat.e, f: mat.f)
    let old = propAABB(local, mat)
    let new = propAABB(local, rotated)
    let ocx = old.x + old.width / 2, ocy = old.y + old.height / 2
    let ncx = new.x + new.width / 2, ncy = new.y + new.height / 2
    return Transform(a: rotated.a, b: rotated.b, c: rotated.c, d: rotated.d,
                     e: rotated.e + (ocx - ncx), f: rotated.f + (ocy - ncy))
}

/// Set shear to `deg` (keeping decomposed rotation AND scale) about the
/// evaluated bbox center — the single-object counterpart of
/// `shear_about_pivot` for the group path.
private func propShearedTransform(_ mat: Transform, _ local: BBox,
                                  _ deg: Double) -> Transform {
    let sx = (mat.a * mat.a + mat.b * mat.b).squareRoot()
    if sx == 0 { return mat }
    let theta = atan2(mat.b, mat.a)
    let det = mat.a * mat.d - mat.b * mat.c
    let sy = det / sx
    let k = -tan(deg * (Double.pi / 180))
    let ct = cos(theta), st = sin(theta)
    let sheared = Transform(a: sx * ct, b: sx * st,
                            c: sy * (k * ct - st), d: sy * (k * st + ct),
                            e: mat.e, f: mat.f)
    let old = propAABB(local, mat)
    let new = propAABB(local, sheared)
    let ocx = old.x + old.width / 2, ocy = old.y + old.height / 2
    let ncx = new.x + new.width / 2, ncy = new.y + new.height / 2
    return Transform(a: sheared.a, b: sheared.b, c: sheared.c, d: sheared.d,
                     e: sheared.e + (ocx - ncx), f: sheared.f + (ocy - ncy))
}

/// Apply a Properties-panel field edit to the selection (decision-5 Part B.2):
/// x/y move (any selection); w/h scale local axes (single); rotation absolute
/// about the bbox center (single); opacity/blend set on every selected element.
public func applyPropertiesField(controller: Controller, field: String, value: Any?) {
    let model = controller.model
    let doc = model.document
    guard !doc.selection.isEmpty else { return }
    let bbox = selectionEvaluatedBounds(doc)
    func num() -> Double? {
        if let d = jsonNumber(value) { return d }
        if let s = value as? String { return Double(s) }
        return nil
    }
    switch field {
    case "x":
        if let v = num() { controller.moveSelection(dx: v - bbox.x, dy: 0) }
    case "y":
        if let v = num() { controller.moveSelection(dx: 0, dy: v - bbox.y) }
    case "opacity":
        if let v = num() {
            let op = max(0, min(100, v)) / 100
            var d = doc
            for es in doc.selection {
                guard let el = doc.tryGetElement(es.path) else { continue }
                d = d.replaceElement(es.path, with: el.withCommon(opacity: op))
            }
            model.editDocument(d)
        }
    case "blend":
        if let s = value as? String, let bm = BlendMode(rawValue: s) {
            var d = doc
            for es in doc.selection {
                guard let el = doc.tryGetElement(es.path) else { continue }
                d = d.replaceElement(es.path, with: el.withCommon(blendMode: bm))
            }
            model.editDocument(d)
        }
    case "w", "h", "rotation", "shear":
        guard !doc.selection.isEmpty else { return }
        // Constrain-proportions: when on, W/H scale BOTH axes by the ratio.
        let constrain = jsonBool(model.stateStore.getPanel("properties_panel_content",
                                                           "prop_constrain")) ?? false
        if doc.selection.count == 1, let es = doc.selection.first {
            // SINGLE: local-axes scale / absolute rotation about its center.
            guard let elem = doc.tryGetElement(es.path) else { return }
            let local = elem.geometricBounds
            let mat = elem.transform ?? .identity
            let newT: Transform
            switch field {
            case "w":
                guard let v = num(), bbox.width > 0 else { return }
                let r = v / bbox.width
                newT = propScaledTransform(mat, local, r, constrain ? r : 1)
            case "h":
                guard let v = num(), bbox.height > 0 else { return }
                let r = v / bbox.height
                newT = propScaledTransform(mat, local, constrain ? r : 1, r)
            case "shear":
                guard let v = num() else { return }
                newT = propShearedTransform(mat, local, v)
            default:
                guard let v = num() else { return }
                newT = propRotatedTransform(mat, local, v)
            }
            model.editDocument(doc.replaceElement(es.path, with: elem.withCommon(transform: newT)))
            return
        }
        // MULTI: transform the whole selection as a group about its bbox
        // (doc-space). W/H scale about the bbox top-left; rotation rotates
        // rigidly about the bbox center by the delta from the first angle.
        let group: Transform
        switch field {
        case "w":
            guard let v = num(), bbox.width > 0 else { return }
            let r = v / bbox.width
            group = Transform.scale(r, constrain ? r : 1).aroundPoint(bbox.x, bbox.y)
        case "h":
            guard let v = num(), bbox.height > 0 else { return }
            let r = v / bbox.height
            group = Transform.scale(constrain ? r : 1, r).aroundPoint(bbox.x, bbox.y)
        case "shear":
            guard let v = num() else { return }
            var cur = 0.0
            if let f = doc.selection.first,
               let ft = doc.tryGetElement(f.path)?.transform {
                cur = propShearAngle(ft)
            }
            let cy = bbox.y + bbox.height / 2
            // shear_about_pivot(value - cur, ., cy): a doc-space horizontal
            // shear about the bbox center y with k = -tan(delta), matching
            // `shearMatrix` (+ slides points above cy RIGHT).
            let k = -tan((v - cur) * (Double.pi / 180))
            group = Transform(a: 1, b: 0, c: k, d: 1, e: -k * cy, f: 0)
        default:
            guard let v = num() else { return }
            var cur = 0.0
            if let f = doc.selection.first,
               let ft = doc.tryGetElement(f.path)?.transform {
                let d = -atan2(ft.b, ft.a) * (180 / Double.pi)
                cur = d == -180 ? 180 : d
            }
            let cx = bbox.x + bbox.width / 2, cy = bbox.y + bbox.height / 2
            group = Transform.rotate(-(v - cur)).aroundPoint(cx, cy)
        }
        var d = doc
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let old = elem.transform ?? .identity
            d = d.replaceElement(es.path, with: elem.withCommon(transform: group.multiply(old)))
        }
        model.editDocument(d)
    default:
        break
    }
}

/// Ids of the artboards that hold NO artwork, in document order, already
/// filtered by the preserve-one rule — exactly what `delete_empty_artboards`
/// may remove. Mirrors Rust `deletable_empty_artboard_ids`
/// (document/evaluated_bounds.rs); read that for the full reasoning.
///
/// The semantics are the action's own, in `workspace/actions.yaml`: *"Native
/// ports compute intersection against the element tree and delete artboards
/// with no intersecting geometry, preserving position 1 if all are empty."*
///
/// Three rules that are easy to get wrong, each pinned by a test:
/// * It reads `elementEvaluatedBBox`, NOT `bounds` — a rect authored at the
///   origin and TRANSFORMED onto artboard B occupies B and leaves A empty.
/// * A shallow walk over each layer's top-level children is sound: a
///   container's evaluated box CONTAINS its members', so a parent that misses
///   an artboard guarantees nothing inside it hits that artboard.
/// * Half-open overlap, matching `rectsIntersect`: an element merely touching
///   an artboard edge covers no area inside it and must not keep it alive.
///
/// The preserve-one rule lives HERE and not in the YAML that consumes this: a
/// `foreach` deleting by id cannot say "unless this is the last one", and a
/// document must keep at least one artboard (`ensureArtboardsInvariant`).
public func deletableEmptyArtboardIds(_ doc: Document) -> [String] {
    var occupied: [BBox] = []
    let resolver = DocResolver(doc)
    for (li, layer) in doc.layers.enumerated() {
        for ci in layer.children.indices {
            if let b = elementBoxOnPage(doc, [li, ci], resolver, { $0.geometricBounds }) { occupied.append(b) }
        }
    }

    let empty = doc.artboards.filter { ab in
        !occupied.contains { b in
            b.x < ab.x + ab.width && b.x + b.width > ab.x
                && b.y < ab.y + ab.height && b.y + b.height > ab.y
        }
    }.map(\.id)

    if !doc.artboards.isEmpty && empty.count == doc.artboards.count {
        return Array(empty.dropFirst())
    }
    return empty
}
