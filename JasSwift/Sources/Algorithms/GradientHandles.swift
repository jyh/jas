import Foundation

// The Gradient tool's handles: where they stand, and what a drag of one writes
// (transcripts/GRADIENT_TOOL.md). Twin of jas_dioxus
// `algorithms/gradient_handles.rs`; the reference is
// workspace_interpreter/gradient_handles.py, and the corpus the three read is
// test_fixtures/gradient_tool/handles.json.
//
// Everything is in the space of the element's own box, on which its gradient is
// laid out: a caller takes the pointer back through the element's transforms
// first, and the handles forward after. A drag is always asked with the
// gradient AS IT WAS AT THE PRESS, so it has no memory: a pointer that comes
// back finds what was there.

typealias GradientPoint = (x: Double, y: Double)

/// One handle, in the order that a tie between two is settled: the first wins.
enum GradientHandle: String, CaseIterable {
    case focus, first, second, center, end, start
}

/// Half away from zero, and never a negative zero.
private func rounded(_ v: Double, _ places: Int) -> Double {
    let k = pow(10.0, Double(places))
    return (v * k).rounded(.toNearestOrAwayFromZero) / k + 0.0
}

/// The counter-clockwise angle of `p` about `origin`, in (-180, 180], to a
/// tenth of a degree; with `shift` to the nearest 45. Nil where a pull is too
/// short to have a direction.
private func angle(from origin: GradientPoint, to p: GradientPoint, shift: Bool) -> Double? {
    let (dx, dy) = (p.x - origin.x, origin.y - p.y)
    guard hypot(dx, dy) >= 1e-9 else { return nil }
    var a = atan2(dy, dx) * (180.0 / .pi)
    if shift { a = rounded(a / 45.0, 0) * 45.0 }
    a = rounded(a, 1)
    return a == -180.0 ? 180.0 : a
}

/// The unit step at `angle`, on a page whose y grows downward.
private func toward(_ angle: Double) -> GradientPoint {
    let r = angle * (.pi / 180.0)
    return (cos(r), -sin(r))
}

/// A percent of a radial, as the panel's fields are bounded.
private func percent(_ v: Double) -> Double { rounded(min(1000.0, max(1.0, v)), 1) }

private func fraction(_ at: Double, _ start: Double, _ side: Double) -> Double {
    side > 0 ? rounded((at - start) / side, 4) : 0.5
}

/// `p`; with `shift` on the nearer of the two lines through `origin`.
private func held(_ origin: GradientPoint, _ p: GradientPoint, _ shift: Bool) -> GradientPoint {
    if !shift { return p }
    return abs(p.x - origin.x) >= abs(p.y - origin.y) ? (p.x, origin.y) : (origin.x, p.y)
}

/// Half the longer side of the box, which a radial's `radius` is a percent of.
private func halfLonger(_ b: GradientBBox) -> Double { max(b.2, b.3) / 2.0 }

private func center(_ g: Gradient, _ b: GradientBBox) -> GradientPoint {
    (b.0 + b.2 * g.centerX, b.1 + b.3 * g.centerY)
}

private func focus(_ g: Gradient, _ b: GradientBBox) -> GradientPoint {
    (b.0 + b.2 * (g.focusX ?? g.centerX), b.1 + b.3 * (g.focusY ?? g.centerY))
}

private func ownFocus(_ g: Gradient) -> Bool { g.focusX != nil || g.focusY != nil }

/// Each handle's place; none for a freeform gradient.
func gradientHandles(_ g: Gradient, _ b: GradientBBox) -> [GradientHandle: GradientPoint] {
    switch g.type {
    case .linear:
        let (mx, my, half) = (b.0 + b.2 / 2.0, b.1 + b.3 / 2.0, hypot(b.2, b.3) / 2.0)
        let u = toward(g.angle)
        return [.start: (mx - u.x * half, my - u.y * half), .end: (mx + u.x * half, my + u.y * half)]
    case .radial:
        let c = center(g, b)
        let first = halfLonger(b) * g.radius / 100.0
        let second = first * g.aspectRatio / 100.0
        let (u, v) = (toward(g.angle), toward(g.angle + 90.0))
        var out: [GradientHandle: GradientPoint] = [
            .center: c, .first: (c.x + u.x * first, c.y + u.y * first),
            .second: (c.x + v.x * second, c.y + v.y * second),
        ]
        if ownFocus(g) { out[.focus] = focus(g, b) }
        return out
    case .freeform:
        return [:]
    }
}

/// `g`, the gradient at the press, after a drag of `handle` from `press` to
/// `p`; nil when nothing is to be written. A focus within `near` of the centre
/// goes back to it.
func gradientDrag(_ g: Gradient, _ b: GradientBBox, _ handle: GradientHandle,
                  press: GradientPoint, to p: GradientPoint, shift: Bool, near: Double) -> Gradient? {
    if p == press { return nil }
    var out = g
    switch (g.type, handle) {
    case (.linear, .start), (.linear, .end):
        guard let a = angle(from: (b.0 + b.2 / 2.0, b.1 + b.3 / 2.0), to: p, shift: shift) else { return nil }
        out.angle = handle == .end ? a : rounded(a > 0 ? a - 180.0 : a + 180.0, 1)
    case (.radial, .center):
        let at = center(g, b)
        let to = held(at, (at.x + p.x - press.x, at.y + p.y - press.y), shift)
        out.centerX = fraction(to.x, b.0, b.2)
        out.centerY = fraction(to.y, b.1, b.3)
        if ownFocus(g) {
            let f = focus(g, b)
            out.focusX = fraction(f.x + to.x - at.x, b.0, b.2)
            out.focusY = fraction(f.y + to.y - at.y, b.1, b.3)
        }
    case (.radial, .focus):
        let (at, c) = (focus(g, b), center(g, b))
        let to = held(at, (at.x + p.x - press.x, at.y + p.y - press.y), shift)
        let back = hypot(to.x - c.x, to.y - c.y) <= near
        out.focusX = back ? nil : fraction(to.x, b.0, b.2)
        out.focusY = back ? nil : fraction(to.y, b.1, b.3)
    case (.radial, .first):
        let (c, longer) = (center(g, b), halfLonger(b))
        guard longer > 0, let a = angle(from: c, to: p, shift: shift) else { return nil }
        out.angle = a
        out.radius = percent(hypot(p.x - c.x, p.y - c.y) / longer * 100.0)
    case (.radial, .second):
        let (c, first) = (center(g, b), halfLonger(b) * g.radius / 100.0)
        guard first > 0 else { return nil }
        let v = toward(g.angle + 90.0)
        out.aspectRatio = percent(abs((p.x - c.x) * v.x + (p.y - c.y) * v.y) / first * 100.0)
    default:
        return nil
    }
    return out
}

/// `g` after a drag that began on no handle; nil when nothing is to be written.
func gradientAnew(_ g: Gradient, _ b: GradientBBox,
                  press: GradientPoint, to p: GradientPoint, shift: Bool) -> Gradient? {
    guard g.type != .freeform, let a = angle(from: press, to: p, shift: shift) else { return nil }
    var out = g
    out.angle = a
    if g.type == .radial {
        let longer = halfLonger(b)
        guard longer > 0 else { return nil }
        out.centerX = fraction(press.x, b.0, b.2)
        out.centerY = fraction(press.y, b.1, b.3)
        out.focusX = nil
        out.focusY = nil
        out.radius = percent(hypot(p.x - press.x, p.y - press.y) / longer * 100.0)
    }
    return out
}

/// The handle under `p`, of `places` in the space that `reach` is measured in:
/// the nearest, and of two at one distance the first of `GradientHandle`. With
/// `alt` a press on the centre takes the focus that stands there.
func gradientHandleHit(_ places: [GradientHandle: GradientPoint], _ p: GradientPoint,
                       reach: Double, alt: Bool) -> GradientHandle? {
    var best: (GradientHandle, Double)?
    for h in GradientHandle.allCases {
        guard let at = places[h] else { continue }
        let d = hypot(at.x - p.x, at.y - p.y)
        if best.map({ d < $0.1 }) ?? (d <= reach) { best = (h, d) }
    }
    guard let (h, _) = best else { return nil }
    return h == .center && alt && places[.focus] == nil ? .focus : h
}
