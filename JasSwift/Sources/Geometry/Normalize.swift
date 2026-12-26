/// SVG opacity normalizer.
///
/// Extracts color alpha into fill/stroke opacity (multiplicative),
/// then sets color alpha to 1.0.  This ensures that element
/// transparency is expressed through opacity attributes rather than
/// color alpha channels.

public func normalizeDocument(_ doc: Document) -> Document {
    Document(
        layers: doc.layers.map { normalizeLayer($0) },
        // Masters get the same opacity normalization as layer content.
        symbols: doc.symbols.map { normalizeElement($0) },
        selectedLayer: doc.selectedLayer,
        selection: doc.selection,
        artboards: doc.artboards,
        artboardOptions: doc.artboardOptions,
        documentSetup: doc.documentSetup,
        printPreferences: doc.printPreferences
    )
}

/// Enforce the unique-id invariant after import (REFERENCE_GRAPH.md §2.5):
/// walk the document in canonical pre-order; the FIRST element to use a given
/// id keeps it, and every later element carrying the same id has its id
/// cleared to nil (first-pre-order-wins). Element ids are then unique within
/// the document, so the live-reference index never collides. A no-op on a
/// document whose ids are already unique (the normal case) — well-formed
/// documents round-trip unchanged; only ill-formed (e.g. foreign-SVG)
/// duplicates are normalized. Called by every document reader. Mirrors the
/// reference implementation's `dedupe_element_ids`.
///
/// The walk descends into group/layer children, the operands a live
/// `CompoundShape` owns, a `TransformedElem`'s child, and `Mask.subtree`:
/// every owned part carries its own `id`, so it is part of the one
/// document-wide id space the invariant speaks about.
public func dedupeElementIds(_ doc: Document) -> Document {
    var seen = Set<String>()
    let layers: [Layer] = doc.layers.map { layer in
        // Walk each top-level layer as an Element so the same pre-order
        // visitor handles the layer's own id and its descendants.
        let walked = dedupeIdsWalk(.layer(layer), &seen)
        guard case .layer(let l) = walked else {
            fatalError("dedupeElementIds: layer walk returned a non-layer element")
        }
        return l
    }
    // The id space spans layers + symbols (SYMBOLS.md §6): the master store is
    // part of the same pre-order walk so a master id can never collide with a
    // layer-element id. Layers walk first (first-pre-order-wins), then symbols.
    let symbols: [Element] = doc.symbols.map { dedupeIdsWalk($0, &seen) }
    return doc.replacing(layers: layers, symbols: symbols)
}

/// The first element to use an id keeps it; a later one carrying it has its own
/// cleared. Twin of Rust `dedupe_ids_walk`.
private func dedupeIdsWalk(_ elem: Element, _ seen: inout Set<String>) -> Element {
    elem.mapPartsIncludingMasks { e in
        guard let id = e.id, !seen.insert(id).inserted else { return e }
        return e.withId(nil)
    }
}

private func normalizeFill(_ fill: Fill) -> Fill {
    Fill(color: fill.color.withAlpha(1.0), opacity: fill.opacity * fill.color.alpha)
}

func normalizeStroke(_ stroke: Stroke) -> Stroke {
    // Preserve every Stroke field — only the color alpha is folded
    // into opacity. Earlier versions of this function dropped
    // dashPattern / miterLimit / align / arrows / dashAlignAnchors,
    // silently losing them on every SVG round-trip.
    Stroke(color: stroke.color.withAlpha(1.0), width: stroke.width,
           linecap: stroke.linecap, linejoin: stroke.linejoin,
           miterLimit: stroke.miterLimit, align: stroke.align,
           dashPattern: stroke.dashPattern,
           dashOffset: (stroke.dashOffset.isFinite && stroke.dashOffset != 0.0) ? stroke.dashOffset : 0.0,
           dashAlignAnchors: stroke.dashAlignAnchors,
           startArrow: stroke.startArrow, endArrow: stroke.endArrow,
           startArrowScale: stroke.startArrowScale,
           endArrowScale: stroke.endArrowScale,
           arrowAlign: stroke.arrowAlign,
           opacity: stroke.opacity * stroke.color.alpha)
}

private func normalizeTspan(_ ts: Tspan) -> Tspan {
    var out = ts
    if case .paint(let f) = out.fill {
        out.fill = .paint(normalizeFill(f))
    }
    if case .paint(let s) = out.stroke {
        out.stroke = .paint(normalizeStroke(s))
    }
    return out
}

/// `elem` with its paint normalized and everything else as it was. Every arm
/// CHANGES A COPY, as Rust's `RectElem { fill, stroke, ..e.clone() }` does. The
/// rebuilds these replaced named their fields one by one, and each field that
/// was not named was lost to every file that was opened, one call after it had
/// been read: in turn the tool origin, the brushes, the gradients and, until
/// 2026-12-18, the blend mode and the mask.
private func normalizeOwnPaint(_ elem: Element) -> Element {
    switch elem {
    case .line(var v):
        v.stroke = v.stroke.map(normalizeStroke)
        return .line(v)
    case .rect(var v):
        (v.fill, v.stroke) = (v.fill.map(normalizeFill), v.stroke.map(normalizeStroke))
        return .rect(v)
    case .ellipse(var v):
        (v.fill, v.stroke) = (v.fill.map(normalizeFill), v.stroke.map(normalizeStroke))
        return .ellipse(v)
    case .polyline(var v):
        (v.fill, v.stroke) = (v.fill.map(normalizeFill), v.stroke.map(normalizeStroke))
        return .polyline(v)
    case .polygon(var v):
        (v.fill, v.stroke) = (v.fill.map(normalizeFill), v.stroke.map(normalizeStroke))
        return .polygon(v)
    case .path(var v):
        (v.fill, v.stroke) = (v.fill.map(normalizeFill), v.stroke.map(normalizeStroke))
        return .path(v)
    case .text(var v):
        (v.fill, v.stroke) = (v.fill.map(normalizeFill), v.stroke.map(normalizeStroke))
        v.tspans = v.tspans.map(normalizeTspan)
        return .text(v)
    case .textPath(var v):
        (v.fill, v.stroke) = (v.fill.map(normalizeFill), v.stroke.map(normalizeStroke))
        v.tspans = v.tspans.map(normalizeTspan)
        return .textPath(v)
    case .group, .layer:
        return elem
    case .live(let v):
        switch v {
        case .compoundShape(var cs):
            (cs.fill, cs.stroke) = (cs.fill.map(normalizeFill), cs.stroke.map(normalizeStroke))
            return .live(.compoundShape(cs))
        case .reference(var r):
            (r.fill, r.stroke) = (r.fill.map(normalizeFill), r.stroke.map(normalizeStroke))
            return .live(.reference(r))
        case .recorded(var rec):
            (rec.fill, rec.stroke) = (rec.fill.map(normalizeFill), rec.stroke.map(normalizeStroke))
            return .live(.recorded(rec))
        case .generated(var ge):
            (ge.fill, ge.stroke) = (ge.fill.map(normalizeFill), ge.stroke.map(normalizeStroke))
            return .live(.generated(ge))
        case .transformed:
            return elem
        }
    }
}

private func normalizeElement(_ elem: Element) -> Element {
    elem.mapPartsIncludingMasks(normalizeOwnPaint)
}

/// Same clone-then-mutate rule as the `.layer` arm above, and for the same
/// reason — see its note.
private func normalizeLayer(_ layer: Layer) -> Layer {
    let walked = Element.layer(layer).mapPartsIncludingMasks(normalizeOwnPaint)
    guard case .layer(let l) = walked else {
        fatalError("normalizeLayer: layer walk returned a non-layer element")
    }
    return l
}
