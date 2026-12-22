import Foundation

/// What an Opacity panel preview tile (`preview: content` or `preview: mask`)
/// draws, per `OPACITY.md §States / §Multi-selection` and row 664.
/// Mirrors Rust `element_preview::OpacityPreviewKind`.
public enum OpacityPreviewKind: String, Equatable {
    case empty = "empty"
    case emptyGlyph = "empty_glyph"
    case element = "element"
    case mask = "mask"
}

/// The tile's background ground: white for content / unclipped mask / empty
/// glyph; black for a clipping mask (`mask.clip == true`).
/// Mirrors Rust `element_preview::PreviewGround`.
public enum PreviewGround: String, Equatable {
    case white = "white"
    case black = "black"

    public var hex: String {
        self == .white ? "#ffffff" : "#000000"
    }
}

/// Resolved decision for one Opacity preview tile.
/// Mirrors Rust `element_preview::OpacityPreviewSpec`.
public struct OpacityPreviewSpec: Equatable {
    public let kind: OpacityPreviewKind
    public let elementPath: ElementPath?
    public let ground: PreviewGround
    public let dimmed: Bool
}

private func pathLess(_ a: ElementPath, _ b: ElementPath) -> Bool {
    for (x, y) in zip(a, b) {
        if x != y { return x < y }
    }
    return a.count < b.count
}

/// One law across ports (`resolveOpacityPreview` / `resolve_opacity_preview`):
/// `(document, selection, key) -> OpacityPreviewSpec`.
public func resolveOpacityPreview(
    _ doc: Document,
    selection: [ElementPath],
    key: String
) -> OpacityPreviewSpec {
    let sorted = selection
        .filter { doc.tryGetElement($0) != nil }
        .sorted(by: pathLess)
    var valid: [ElementPath] = []
    for p in sorted {
        if valid.last != p { valid.append(p) }
    }

    switch key {
    case "content":
        if let first = valid.first {
            return OpacityPreviewSpec(kind: .element, elementPath: first, ground: .white, dimmed: false)
        }
        return OpacityPreviewSpec(kind: .empty, elementPath: nil, ground: .white, dimmed: false)

    case "mask":
        let emptyGlyph = OpacityPreviewSpec(kind: .emptyGlyph, elementPath: nil, ground: .white, dimmed: false)
        if valid.isEmpty { return emptyGlyph }
        var masks: [Mask] = []
        masks.reserveCapacity(valid.count)
        for p in valid {
            guard let m = doc.tryGetElement(p)?.mask else { return emptyGlyph }
            masks.append(m)
        }
        let first = masks[0]
        if !masks.dropFirst().allSatisfy({ $0 == first }) {
            return emptyGlyph
        }
        return OpacityPreviewSpec(
            kind: .mask,
            elementPath: valid[0],
            ground: first.clip ? .black : .white,
            dimmed: first.disabled
        )

    default:
        return OpacityPreviewSpec(kind: .empty, elementPath: nil, ground: .white, dimmed: false)
    }
}

private let emptyMaskGlyphSvg =
    ##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" preserveAspectRatio="xMidYMid meet"><rect width="40" height="40" fill="#ffffff"/><circle cx="20" cy="20" r="11" fill="none" stroke="#888888" stroke-width="2"/><line x1="12.2" y1="27.8" x2="27.8" y2="12.2" stroke="#888888" stroke-width="2" stroke-linecap="round"/></svg>"##

private func blankGroundSvg(_ ground: PreviewGround, dimmed: Bool) -> String {
    let hex = ground.hex
    let dimMarker = dimmed ? #"<g opacity="0.3333"/>"# : ""
    return #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" preserveAspectRatio="xMidYMid meet"><rect width="40" height="40" fill=""# + hex + #""/>"# + dimMarker + "</svg>"
}

private func framedPreviewSvg(_ elem: Element, ground: PreviewGround, dimmed: Bool) -> String {
    let b = boxInParent(elem, elem.bounds)
    if !b.width.isFinite || !b.height.isFinite || b.width <= 0 || b.height <= 0 {
        return blankGroundSvg(ground, dimmed: dimmed)
    }
    let ptToPx = 96.0 / 72.0
    let x = b.x * ptToPx, y = b.y * ptToPx, w = b.width * ptToPx, h = b.height * ptToPx
    let side = max(max(w, h) * 1.12, 1.0)
    let vx = x + w * 0.5 - side * 0.5
    let vy = y + h * 0.5 - side * 0.5
    let hex = ground.hex
    let (defs, body) = thumbnailBodyAndDefs(elem)
    let content = dimmed ? #"<g opacity="0.3333">"# + body + "</g>" : body
    return #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:jas="urn:jas:1" viewBox=""#
        + "\(vx) \(vy) \(side) \(side)"
        + #"" preserveAspectRatio="xMidYMid meet">"#
        + defs
        + #"<rect x=""# + "\(vx)" + #"" y=""# + "\(vy)" + #"" width=""# + "\(side)" + #"" height=""# + "\(side)" + #"" fill=""# + hex + #""/>"#
        + content
        + "</svg>"
}

/// Build the ground and complete, self-declaring SVG thumbnail for an Opacity
/// panel preview tile (`key` = `"content"` or `"mask"`).
/// Mirrors Rust `element_preview::opacity_preview_svg`.
public func opacityPreviewSvg(_ doc: Document, key: String) -> (ground: PreviewGround, svg: String) {
    let sel = doc.selection.map(\.path)
    let spec = resolveOpacityPreview(doc, selection: sel, key: key)
    let svg: String
    switch spec.kind {
    case .empty:
        svg = blankGroundSvg(spec.ground, dimmed: false)
    case .emptyGlyph:
        svg = emptyMaskGlyphSvg
    case .element:
        if let path = spec.elementPath, let elem = doc.tryGetElement(path) {
            let unmasked = withMask(elem, mask: nil)
            svg = framedPreviewSvg(unmasked, ground: spec.ground, dimmed: false)
        } else {
            svg = blankGroundSvg(spec.ground, dimmed: false)
        }
    case .mask:
        if let path = spec.elementPath, let mask = doc.tryGetElement(path)?.mask {
            svg = framedPreviewSvg(mask.subtreeElement, ground: spec.ground, dimmed: spec.dimmed)
        } else {
            svg = emptyMaskGlyphSvg
        }
    }
    return (spec.ground, svg)
}
