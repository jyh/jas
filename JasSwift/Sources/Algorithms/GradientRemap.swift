import Foundation

/// Re-express a LINEAR gradient's stop locations on a sub-region of the element
/// it was authored on. Geometry-only: no document, no element.
///
/// Port of `jas_dioxus/src/algorithms/gradient_remap.rs`. Keep in lockstep; the
/// cross-language corpus (`test_fixtures/algorithms/gradient_remap.json`) gates
/// the pair.
///
/// # Why this exists
///
/// A gradient in this model carries **no position**. A linear gradient is an
/// `angle` plus a list of stops, and the painter resolves it against the
/// element's OWN bounding box: the ramp runs from `centre - halfDiag * u` to
/// `centre + halfDiag * u`, where `u = (cos t, -sin t)` and `halfDiag` is half
/// the bbox diagonal.
///
/// So when an element is SPLIT — a severing path erase, whose fragments each
/// inherit the parent's gradient verbatim — every fragment re-fits the whole
/// ramp to its own smaller box. Three fragments of a red-to-blue hull each run
/// the full red-to-blue instead of each showing its slice.
///
/// # What it does NOT do
///
/// - **RADIAL** is remapped by `remapRadialGradient`: its oval's centre, focus
///   and first half-axis are re-expressed in `fragment`'s box fractions
///   (`centerX`, `centerY`, `focusX`, `focusY`, `radius`) so `place(on:)` draws
///   the exact same oval on `fragment` without touching `stops`, `angle`,
///   `aspectRatio` or `spreadMethod` (row 633).
/// - **FREEFORM is not remapped.** Freeform gradients carry nodes, not stops,
///   and the painter builds no brush for them.
/// - **`midpointToNext` is carried through unchanged.** It is the one field
///   this remap does not correct, and it is not a visible error today because
///   the painter never reads it: it builds its colour stops from `location`,
///   `color` and `opacity` only.

/// A bounding box as `(x, y, w, h)`.
public typealias GradientBBox = (Double, Double, Double, Double)

/// Scalar position of a bbox centre along the gradient direction, and half the
/// bbox diagonal — the two numbers that place a linear ramp.
///
/// `u = (cos t, -sin t)` matches the painter exactly, y-down negation included.
private func gradientAxisFrame(_ bbox: GradientBBox,
                               _ angleDeg: Double) -> (Double, Double) {
    let (bx, by, bw, bh) = bbox
    let rad = angleDeg * (Double.pi / 180)
    let ux = cos(rad)
    let uy = -sin(rad)
    let cx = bx + bw / 2.0
    let cy = by + bh / 2.0
    let halfDiag = (bw * bw + bh * bh).squareRoot() / 2.0
    return (cx * ux + cy * uy, halfDiag)
}

/// Linear blend of two stops' colour and opacity at fraction `t` from `a` to
/// `b`, channel-wise in sRGB — the space the ramp is interpolated in
/// downstream. A stop's colour is stored as a string, `#rrggbb`, so the result
/// re-quantises to 8 bits per channel; Rust's twin rounds identically
/// (`round`, half away from zero) and the corpus compares the hex exactly.
private func gradientBlend(_ a: GradientStop, _ b: GradientStop,
                           _ t: Double) -> (String, Double) {
    let ca = Color.fromHex(a.color) ?? Color.black
    let cb = Color.fromHex(b.color) ?? Color.black
    let (ar, ag, ab, aa) = ca.toRgba()
    let (br, bg, bb, ba) = cb.toRgba()
    func mix(_ x: Double, _ y: Double) -> Double { x + (y - x) * t }
    let blended = Color(r: mix(ar, br), g: mix(ag, bg),
                        b: mix(ab, bb), a: mix(aa, ba))
    return ("#" + blended.toHex(), mix(a.opacity, b.opacity))
}

/// Colour and opacity of the ramp at remapped location `at`, given stops whose
/// `location`s are the REMAPPED ones (already possibly outside `[0, 100]`) in
/// non-decreasing order. Before the first stop and after the last, a linear
/// gradient paints the end colour flat, which is what the clamped arms return.
private func gradientSample(_ remapped: [GradientStop],
                            _ at: Double) -> (String, Double) {
    let first = remapped[0]
    let last = remapped[remapped.count - 1]
    if at <= first.location { return (first.color, first.opacity) }
    if at >= last.location { return (last.color, last.opacity) }
    for i in 0..<(remapped.count - 1) {
        let a = remapped[i], b = remapped[i + 1]
        if at >= a.location && at <= b.location {
            let span = b.location - a.location
            // Coincident stops are a hard colour break; take the later one,
            // which is what a zero-width segment means.
            if span <= 0.0 { return (b.color, b.opacity) }
            return gradientBlend(a, b, (at - a.location) / span)
        }
    }
    return (last.color, last.opacity)
}

/// Remap `stops` (a LINEAR gradient's, authored against `parent`) onto the
/// sub-region `fragment`, both at the same `angleDeg`.
///
/// Returns stops whose `location`s all lie in `[0, 100]` and which paint the
/// same colours over `fragment` that the parent's ramp painted there.
///
/// Returns the input unchanged when there is nothing to do or nothing to do it
/// with: fewer than two stops (the painter refuses to build a brush at all), or
/// a fragment whose diagonal is zero (a degenerate box has no span to map onto,
/// and dividing by it would produce infinities).
public func remapLinearStops(_ stops: [GradientStop],
                             angleDeg: Double,
                             parent: GradientBBox,
                             fragment: GradientBBox) -> [GradientStop] {
    if stops.count < 2 { return stops }
    let (parentCentre, parentHalf) = gradientAxisFrame(parent, angleDeg)
    let (fragCentre, fragHalf) = gradientAxisFrame(fragment, angleDeg)
    if fragHalf <= 0.0 { return stops }

    // A stop at parent location L sits at absolute position
    //   parentCentre + (2L/100 - 1) * parentHalf
    // and the fragment's own ramp spans fragCentre +/- fragHalf, so
    //   L' = 50 * ( (absolute - fragCentre) / fragHalf + 1 ).
    let remapped: [GradientStop] = stops.map { s in
        let absolute = parentCentre + (2.0 * s.location / 100.0 - 1.0) * parentHalf
        return GradientStop(color: s.color, opacity: s.opacity,
                            location: 50.0 * ((absolute - fragCentre) / fragHalf + 1.0),
                            midpointToNext: s.midpointToNext)
    }
    return cutToLine(remapped)
}

/// `remapped` (at least one stop) clipped to `[0, 100]`. Interior stops survive as
/// they are; the two ends are replaced by SAMPLES of the remapped ramp, so the
/// colour at the fragment's own edges is the colour the parent's ramp had there.
func cutToLine(_ remapped: [GradientStop]) -> [GradientStop] {
    var out: [GradientStop] = []
    out.reserveCapacity(remapped.count + 2)
    let (c0, o0) = gradientSample(remapped, 0.0)
    out.append(GradientStop(color: c0, opacity: o0, location: 0.0,
                            midpointToNext: remapped[0].midpointToNext))
    for s in remapped where s.location > 0.0 && s.location < 100.0 {
        out.append(s)
    }
    let (c1, o1) = gradientSample(remapped, 100.0)
    out.append(GradientStop(color: c1, opacity: o1, location: 100.0,
                            midpointToNext: remapped[remapped.count - 1].midpointToNext))
    return out
}

/// Re-express a RADIAL gradient authored against `parent` onto `fragment` so
/// `place(on: fragment)` places the exact same oval (same centre, focus, first
/// half-axis, aspect ratio, angle, stops and spread method) in local space
/// (row 633). Mirrors Rust `gradient_remap::remap_radial_gradient`.
public func remapRadialGradient(_ g: Gradient,
                                parent: GradientBBox,
                                fragment: GradientBBox) -> Gradient {
    if g.stops.count < 2 || parent == fragment { return g }
    let (px, py, pw, ph) = parent
    let (fx, fy, fw, fh) = fragment
    let parentSpan = max(pw, ph)
    let fragSpan = max(fw, fh)
    if parentSpan <= 0.0 || fragSpan <= 0.0 { return g }
    func mapX(_ t: Double) -> Double { fw > 0.0 ? (px + pw * t - fx) / fw : t }
    func mapY(_ t: Double) -> Double { fh > 0.0 ? (py + ph * t - fy) / fh : t }
    var out = g
    out.centerX = mapX(g.centerX)
    out.centerY = mapY(g.centerY)
    out.focusX = g.focusX.map(mapX)
    out.focusY = g.focusY.map(mapY)
    out.radius = g.radius * (parentSpan / fragSpan)
    return out
}

// MARK: - The boolean operations (specification/BOOLEAN.md, *Gradients*)

/// How near a stop lies to an end of the scale that is on it.
private let onEnd = 1e-9

/// `g`, which lay on the box `old`, told anew for the box `new`, so that every
/// place keeps its colour. `k` leads from the coordinates of `old` into those of
/// `new`; nil when they are the same. The path eraser does less: it has
/// `remapLinearStops`. The twin of Rust's `gradient_remap::kept_in_place`.
func keptInPlace(_ g: Gradient, old: GradientBBox, new: GradientBBox, through k: Transform?) -> Gradient {
    if g.stops.count < 2 || g.type == .freeform || (k != nil && k?.inverse() == nil) {
        return g
    }
    func near(_ a: Double, _ b: Double) -> Bool { abs(a - b) <= 1e-5 }
    let same = near(old.0, new.0) && near(old.1, new.1)
        && near(old.0 + old.2, new.0 + new.2) && near(old.1 + old.3, new.1 + new.3)
    switch (g.type, k) {
    case (_, nil) where same: return g
    case (.radial, nil): return remapRadialGradient(g, parent: old, fragment: new)
    case (.radial, let k?): return radialThrough(g, old, new, k)
    default: return linearThrough(g, old, new, k)
    }
}

private extension GradientStop {
    func at(_ location: Double) -> GradientStop {
        GradientStop(color: color, opacity: opacity, location: location, midpointToNext: midpointToNext)
    }
}

private func linearThrough(_ g: Gradient, _ old: GradientBBox, _ new: GradientBBox, _ k: Transform?) -> Gradient {
    // A stop outside the scale is not painted.
    var row = g.stops.filter { (0.0...100.0).contains($0.location) }
    row.sort { $0.location.totalOrder($1.location) < 0 }
    func half(_ b: GradientBBox) -> Double { hypot(b.2, b.3) / 2.0 }
    func middle(_ b: GradientBBox) -> Pt { (b.0 + b.2 / 2.0, b.1 + b.3 / 2.0) }
    if row.isEmpty || !(half(new) > 0.0) {
        return g
    }
    let rad = g.angle * (Double.pi / 180)
    let u = (cos(rad), -sin(rad))
    // The new direction is square to where K takes the lines of one colour.
    var v = u, angle = g.angle
    if let k {
        func along(_ p: Pt) -> Pt { (k.a * p.0 + k.c * p.1, k.b * p.0 + k.d * p.1) }
        let w = along((-u.1, u.0)), on = along(u)
        let l = hypot(w.0, w.1)
        v = (w.1 / l, -w.0 / l)
        if v.0 * on.0 + v.1 * on.1 < 0.0 {
            v = (-v.0, -v.1)
        }
        angle = atan2(-v.1, v.0) * (180 / Double.pi)
    }
    let c0 = middle(old), k0 = half(old), c1 = middle(new), k1 = half(new)
    row = row.map { s in
        let out = (2.0 * s.location / 100.0 - 1.0) * k0
        var p = (c0.0 + out * u.0, c0.1 + out * u.1)
        if let k {
            p = k.applyPoint(p.0, p.1)
        }
        var location = 50.0 * (((p.0 - c1.0) * v.0 + (p.1 - c1.1) * v.1) / k1 + 1.0)
        for end in [0.0, 100.0] where abs(location - end) < onEnd {
            location = end
        }
        return s.at(location)
    }
    var told = g
    told.angle = angle
    switch g.spreadMethod {
    case .pad: told.stops = cutInside(row)
    case .repeat: (told.stops, told.spreadMethod) = oneLength(row, turns: false)
    case .reflect: (told.stops, told.spreadMethod) = oneLength(row, turns: true)
    }
    return told
}

/// The row of a gradient that goes on over and over: the length from the first
/// stop to the last, moved into 0 to 100. Where it does not fit in there, what
/// is seen of it, which goes on no more.
private func oneLength(_ row: [GradientStop], turns: Bool) -> ([GradientStop], SpreadMethod) {
    let first = row[0].location, last = row[row.count - 1].location
    let length = last - first
    let goesOn: SpreadMethod = turns ? .reflect : .repeat
    if length <= onEnd {
        return (cutInside(row), .pad)
    }
    if first >= 0.0 && last <= 100.0 {
        return (row, goesOn)
    }
    func moved(_ n: Double) -> [GradientStop] {
        let begin = first + n * length
        if !turns || n.truncatingRemainder(dividingBy: 2.0) == 0.0 {
            return row.map { $0.at(begin + ($0.location - first)) }
        }
        let m = row.count
        return (0..<m).map { i in
            let s = row[m - 1 - i]
            // The middle between two stops is told by the first of them.
            let midpoint = i + 1 < m ? 100.0 - row[m - 2 - i].midpointToNext : s.midpointToNext
            return GradientStop(color: s.color, opacity: s.opacity, location: begin + (last - s.location),
                                midpointToNext: midpoint)
        }
    }
    let n = (-(first + onEnd) / length).rounded(.up)
    let this = moved(n)
    if this[this.count - 1].location <= 100.0 + onEnd {
        return (this.map { $0.at($0.location.held(0.0, 100.0)) }, goesOn)
    }
    return (cutInside(moved(n - 1.0) + this), .pad)
}

/// `row` cut to 0 to 100, with a stop at each end in the colour that it has
/// there; on a hard edge that of the inner side.
private func cutInside(_ row: [GradientStop]) -> [GradientStop] {
    let first = row[0], last = row[row.count - 1]
    func between(_ a: GradientStop, _ b: GradientStop, _ at: Double) -> (String, Double) {
        let t = (at - a.location) / (b.location - a.location)
        if t <= 0.0 { return (a.color, a.opacity) }
        return t >= 1.0 ? (b.color, b.opacity) : gradientBlend(a, b, t)
    }
    let begin: (String, Double)
    if let i = row.lastIndex(where: { $0.location <= 0.0 }) {
        begin = i + 1 == row.count ? (last.color, last.opacity) : between(row[i], row[i + 1], 0.0)
    } else {
        begin = (first.color, first.opacity)
    }
    let end: (String, Double)
    if let i = row.firstIndex(where: { $0.location >= 100.0 }) {
        end = i == 0 ? (first.color, first.opacity) : between(row[i - 1], row[i], 100.0)
    } else {
        end = (last.color, last.opacity)
    }
    return [GradientStop(color: begin.0, opacity: begin.1, location: 0.0, midpointToNext: first.midpointToNext)]
        + row.filter { $0.location > 0.0 && $0.location < 100.0 }
        + [GradientStop(color: end.0, opacity: end.1, location: 100.0, midpointToNext: last.midpointToNext)]
}

/// A radial through `k`: its oval becomes another oval.
private func radialThrough(_ g: Gradient, _ old: GradientBBox, _ new: GradientBBox, _ k: Transform) -> Gradient {
    let was = g.place(on: old)
    func part(_ x: Double, _ y: Double) -> Pt {
        let p = k.applyPoint(x, y)
        return (new.2 > 0.0 ? (p.0 - new.0) / new.2 : 0.5, new.3 > 0.0 ? (p.1 - new.1) / new.3 : 0.5)
    }
    let r = was.first, q = was.ratio
    let rad = was.angle * (Double.pi / 180)
    let sine = sin(rad), cosine = cos(rad)
    // The stretch (r, q·r), the turn, and K without its shift.
    let ta = cosine * r, tb = -sine * r, tc = sine * q * r, td = cosine * q * r
    let n = (k.a * ta + k.c * tb, k.b * ta + k.d * tb, k.a * tc + k.c * td, k.b * tc + k.d * td)
    let e = n.0 * n.0 + n.2 * n.2, f = n.0 * n.1 + n.2 * n.3, h = n.1 * n.1 + n.3 * n.3
    let r1 = ((e + h) / 2.0 + hypot((e - h) / 2.0, f)).squareRoot()
    let r2 = abs(n.0 * n.3 - n.1 * n.2) / r1
    let span = fmax(new.2, new.3) / 2.0
    if !(r1 > 0.0 && span > 0.0) {
        return g
    }
    // A circle has no angle.
    let round = hypot(e - h, 2.0 * f) <= 1e-12 * (e + h)
    var out = g
    (out.centerX, out.centerY) = part(was.center.x, was.center.y)
    if g.focusX != nil || g.focusY != nil {
        let focus = part(was.focus.x, was.focus.y)
        (out.focusX, out.focusY) = (focus.0, focus.1)
    }
    out.radius = 100.0 * r1 / span
    out.aspectRatio = round ? 100.0 : 100.0 * r2 / r1
    out.angle = round ? 0.0 : -0.5 * (atan2(2.0 * f, e - h) * (180 / Double.pi))
    return out
}
