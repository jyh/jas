import Foundation

/// A step of the view that glides (EFFECTS.md, *Changing the view*): the way
/// from the view that is shown to the one the step leads to. Twin of Rust's
/// `document/view_glide.rs`.
public struct ShownView: Equatable {
    public var zoom: Double
    public var x: Double
    public var y: Double
    public init(zoom: Double, x: Double, y: Double) { self.zoom = zoom; self.x = x; self.y = y }

    /// The view at the part `t` of the way to `to`, 0 to 1. It starts fast and
    /// ends slowly; the zoom grows by the same factor in the same way, and the
    /// offsets go with it in a straight line, so the point that both views show
    /// at the same place stays there all the way.
    public func onTheWay(to: ShownView, _ t: Double) -> ShownView {
        if t >= 1 { return to }
        let u = 1 - max(t, 0)
        let p = 1 - u * u * u
        let z = zoom * pow(to.zoom / zoom, p)
        let q = abs(to.zoom / zoom - 1) < 1e-6 ? p : (z - zoom) / (to.zoom - zoom)
        return ShownView(zoom: z, x: x + (to.x - x) * q, y: y + (to.y - y) * q)
    }
}

/// How long a step glides, in milliseconds.
public let glideMs = 160.0

struct ViewGlide {
    let from: ShownView
    let to: ShownView
    /// The time of its first frame; none until there was one.
    var begun: Double?
}

extension Model {
    /// The view that is shown.
    public var view: ShownView { ShownView(zoom: zoomLevel, x: viewOffsetX, y: viewOffsetY) }

    private func show(_ v: ShownView) {
        if zoomLevel != v.zoom { zoomLevel = v.zoom }
        if viewOffsetX != v.x { viewOffsetX = v.x }
        if viewOffsetY != v.y { viewOffsetY = v.y }
    }

    /// True while a step is gliding.
    public var isGliding: Bool { glide != nil }

    /// A step that glides is at its end now. Whoever reads or changes the view
    /// next starts from there: a press, a scroll, the next step.
    public func finishGlide() {
        guard let g = glide else { return }
        glide = nil
        show(g.to)
    }

    /// The view has been changed at one stroke; let it glide there from `shown`,
    /// the view before, where it may.
    public func glide(from shown: ShownView) {
        let to = view
        guard mayGlide, shown != to, shown.zoom > 0, to.zoom > 0 else { return }
        glide = ViewGlide(from: shown, to: to, begun: nil)
        show(shown)
    }

    /// One frame of the glide, at the time `now` in milliseconds. False when it
    /// has come to its end.
    @discardableResult
    public func stepGlide(now: Double) -> Bool {
        guard let g = glide else { return false }
        let begun = g.begun ?? now
        glide?.begun = begun
        let t = (now - begun) / glideMs
        if t >= 1 { glide = nil }
        show(g.from.onTheWay(to: g.to, t))
        return t < 1
    }
}
