import CoreGraphics
import Foundation

// Smart Snapping, the part of the tools: before each event of the pointer the
// tool's `snap` entries say what it lets catch, and the tool gets the caught
// place as the place of the pointer (specification/SNAPPING.md, *For the
// tools*). Twin of jas_dioxus `tools/snapping.rs`.

/// So many dots from the press the hand must have been before anything catches
/// anew: a click stays a click.
private let aMove = 4.0

/// What was looked up around, and for what: a drag asks the same again at every
/// move.
private struct SnapQuestion: Equatable {
    let view: [Double]
    let snapping: Snapping
    let entered: ElementPath?
    let moving: [ElementPath]
    let artboards: [String]?
    let copy: Bool
    let points: Bool
    let generation: UInt64?
}

/// From the press to the release.
private struct SnapGesture {
    let press: BoxPoint
    /// The place that the press got.
    let kept: BoxPoint
    var far = false
    /// The drawing after the press, which every move is measured against.
    let doc: Document
    /// What the document was at after the tool's last event; something else that
    /// writes in between (an arrow key, Undo) ends the catching of this drag.
    var generation: UInt64
    var left = false
}

struct SnapHost {
    private var gesture: SnapGesture?
    private var known: (asked: SnapQuestion, around: SnapAround)?
    /// What shows now that something was caught.
    private(set) var marks: [SnapMark] = []

    /// One event of the pointer, as the tool would get it without catching.
    struct Pointer {
        let at: BoxPoint
        let press: Bool
        let shift: Bool
        let alt: Bool
    }

    mutating func forget() { self = SnapHost() }

    /// The press has been handled: the drag begins.
    mutating func begin(press: BoxPoint, kept: BoxPoint, model: Model) {
        gesture = SnapGesture(press: press, kept: kept, doc: model.document, generation: model.generation)
    }

    mutating func handled(_ model: Model) { gesture?.generation = model.generation }

    /// What was around is forgotten too: until the next drag anything may change.
    mutating func end() {
        gesture = nil
        known = nil
        marks = []
    }

    /// Where the tool gets the pointer. `entries` are its `snap`, `ctx` what its
    /// expressions see, with the event as it came.
    mutating func place(_ entries: [[String: Any]], _ ctx: [String: Any], _ pointer: Pointer, _ model: Model) -> BoxPoint {
        let p = pointer.at
        let zoom = model.zoomLevel > 0 ? model.zoomLevel : 1
        if pointer.press { end() }
        if let g = gesture {
            if hypot(p.x - g.press.x, p.y - g.press.y) * zoom > aMove { gesture?.far = true }
            if g.generation != model.generation { gesture?.left = true }
        }
        func truthy(_ v: Any?) -> Bool {
            if let s = v as? String { return evaluate(s, context: ctx).toBool() }
            return jsonBool(v) ?? false
        }
        guard let entry = entries.first(where: { $0["if"] == nil || truthy($0["if"]) }) else {
            marks = []
            return p
        }
        let what = entry["catch"] as? String ?? "none"
        let along = gesture.map { g in (g.kept.x + (p.x - g.press.x), g.kept.y + (p.y - g.press.y)) }
        if let g = gesture, let along, what == "none" || !g.far { return along }
        marks = []
        guard what != "none", let snapping = model.snapping, !(gesture?.left ?? false),
              let place = caught(entry, what, ctx, pointer, model, snapping, zoom, copy: truthy(entry["copy"])) else {
            // A point that was pressed goes as the hand goes, from where it was pressed.
            return entry["x"] != nil ? along ?? p : p
        }
        // What shows it is for the button that is held, not for the Pen's way to
        // its next point.
        if pointer.press || gesture != nil { marks = place.marks }
        return place.to
    }

    private mutating func caught(
        _ entry: [String: Any], _ what: String, _ ctx: [String: Any], _ pointer: Pointer, _ model: Model,
        _ snapping: Snapping, _ zoom: Double, copy: Bool
    ) -> (to: BoxPoint, marks: [SnapMark])? {
        let p = pointer.at, doc = gesture?.doc ?? model.document
        func pair(_ a: String, _ b: String) -> BoxPoint? {
            func number(_ key: String) -> Double? {
                (entry[key] as? String).flatMap { jsonNumber(evaluate($0, context: ctx).toAny()) }
            }
            guard let x = number(a), let y = number(b) else { return nil }
            return (x, y)
        }
        let add = { (a: BoxPoint, d: BoxPoint) -> BoxPoint in (a.x + d.x, a.y + d.y) }
        let hold = pointer.shift ? entry["hold"] as? String ?? "none" : "none"
        let holds = hold != "none"
        let press = gesture?.press ?? p
        // The place that the tool got for the press: its own way begins there.
        let kept = gesture?.kept ?? p
        let wayOfTheHand: BoxPoint = (p.x - press.x, p.y - press.y)
        let window = { () -> SnapEdges in
            let l = -model.viewOffsetX / zoom, t = -model.viewOffsetY / zoom
            return SnapEdges(l, t, l + model.viewportW / zoom, t + model.viewportH / zoom)
        }()
        let entered = model.layersIsolationStack.last
        func look(_ moving: [ElementPath], points: Bool) -> SnapLook {
            SnapLook(doc: doc, moving: moving, copy: copy, entered: entered, window: window, snapping: snapping, points: points)
        }

        // What moves, where it is without catching; the one way that it can go;
        // and where the hand is then.
        var moving: [ElementPath] = [], artboards: [String]?
        let moved: SnapMoved, way: BoxPoint?, hand: BoxPoint
        // A point under the hand itself gets exactly the numbers of the line.
        var theHandItself = false
        switch what {
        case "point":
            let lay = pair("x", "y")
            // Named, but not there: what was pressed does not move.
            if entry["x"] != nil && lay == nil { return nil }
            if let lay {
                moving = doc.selection.filter { if case .partial(let s) = $0.kind, s.count == 0 { return false } else { return true } }
                    .map { drawnPath(doc, $0.path) }
                let d = holds && gesture != nil ? snapHeld(hold, wayOfTheHand) : wayOfTheHand
                moved = .point(add(lay, d))
                (way, hand) = (holds && gesture != nil ? d : nil, add(kept, d))
            } else {
                theHandItself = true
                let from = pair("from_x", "from_y")
                if holds, let base = from ?? gesture?.kept {
                    let d = snapHeld(hold, (p.x - base.x, p.y - base.y))
                    (moved, way, hand) = (.point(add(base, d)), d, add(base, d))
                } else {
                    (moved, way, hand) = (.point(p), nil, p)
                }
            }
        case "selection", "artboards":
            let whole: SnapEdges
            if what == "selection" {
                moving = heldByTheBox(doc)
                guard let all = look(moving, points: false).moved() else { return nil }
                whole = all
            } else {
                let ids = artboardsOf(ctx, copy: copy)
                guard let all = snapArtboardsBox(doc, ids) else { return nil }
                (whole, artboards) = (all, ids)
            }
            let d = holds ? snapHeld(hold, wayOfTheHand) : wayOfTheHand
            (moved, way, hand) = (SnapMoved.box(whole).moved(by: d), holds ? d : nil, add(press, d))
        case "box":
            guard let hit = (entry["hit"] as? String).flatMap({ evaluate($0, context: ctx).toAny() as? String }),
                  let b = boxed(doc), let taken = b.shape.taken(hit, alt: pointer.alt),
                  let pull = b.shape.pull(hit, from: press, to: p, shift: pointer.shift, alt: pointer.alt, frame: b.frame != nil)
            else { return nil }
            moving = heldByTheBox(doc)
            let now = b.shape.pulled(pull).applyPoint(taken.at.x, taken.at.y)
            moved = .point((now.0, now.1))
            way = taken.ofASide || pointer.shift ? (now.0 - taken.still.x, now.1 - taken.still.y) : nil
            // The hand on the same way, so that the pull gives this place again.
            hand = add(press, (now.0 - taken.at.x, now.1 - taken.at.y))
        default:
            return nil
        }

        let asked = SnapQuestion(
            view: [model.zoomLevel, model.viewOffsetX, model.viewOffsetY, model.viewportW, model.viewportH],
            snapping: snapping, entered: entered, moving: moving, artboards: artboards, copy: copy, points: what == "point",
            generation: gesture == nil ? model.generation : nil)
        if known?.asked != asked {
            known = (asked, artboards.map { snapAroundArtboards(doc, moving: $0, copy: copy, window: window) }
                     ?? look(moving, points: what == "point").around())
        }
        guard let around = known?.around, let c = snapCatch(around, moved, way: way, reach: snapping.reach / zoom) else { return nil }
        let there = c.to.map { SnapMoved.point($0) } ?? moved.moved(by: c.by)
        let to = theHandItself ? c.to ?? add(hand, c.by) : add(hand, c.by)
        return (to, snapMarks(around, there, way: way))
    }

    /// The pink lines, over the tool's own overlay.
    func draw(_ model: Model, _ cg: CGContext) {
        if marks.isEmpty { return }
        // The middle of the dot it falls in: between two dots the line would be pale.
        let dot = { (p: BoxPoint) in
            CGPoint(x: (p.x * model.zoomLevel + model.viewOffsetX).rounded(.down) + 0.5,
                    y: (p.y * model.zoomLevel + model.viewOffsetY).rounded(.down) + 0.5)
        }
        cg.saveGState()
        cg.setLineDash(phase: 0, lengths: [])
        cg.setStrokeColor(CGColor(srgbRed: 214 / 255, green: 21 / 255, blue: 124 / 255, alpha: 1))
        cg.setLineWidth(1)
        for mark in marks {
            switch mark {
            case .line(let a, let b):
                cg.strokeLineSegments(between: [dot(a), dot(b)])
            case .cross(let at):
                let c = dot(at)
                cg.strokeLineSegments(between: [
                    CGPoint(x: c.x - 6.5, y: c.y), CGPoint(x: c.x + 6.5, y: c.y),
                    CGPoint(x: c.x, y: c.y - 6.5), CGPoint(x: c.x, y: c.y + 6.5),
                ])
            }
        }
        cg.restoreGState()
    }
}

/// The artboards that a drag of the Artboard tool moves: the selected ones, else
/// the pressed one; a copy is of the pressed one alone.
private func artboardsOf(_ ctx: [String: Any], copy: Bool) -> [String] {
    let document = ctx["active_document"] as? [String: Any]
    let ids = (document?["artboards_panel_selection_ids"] as? [Any])?.compactMap { $0 as? String } ?? []
    if !copy && !ids.isEmpty { return ids }
    // Once the copy is made, the pressed one is its source.
    let tool = (ctx["tool"] as? [String: Any])?["artboard"] as? [String: Any]
    return (tool?["duplicate_source_id"] as? String ?? tool?["hit_artboard_id"] as? String).map { [$0] } ?? []
}
